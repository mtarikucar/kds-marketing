//! The agent's plan (design 2026-11-10 §8.4): one structured decision, checked whole. A plan
//! that is not well formed is the caller's mistake (`VALIDATION`, naming the field) and counts
//! for nothing; a well-formed plan that breaks a rule is refused with every finding, counted,
//! and after the third in a row the campaign waits for a person.
use super::{
    build, check_money, live_claim, load, open_tx,
    platform::{self, MAX_KEYWORD_WORDS, PlatformRules, TextList},
    refuse, save,
};
use crate::{
    ctx::Ctx,
    error::{AppError, ErrorCode},
    ports::{TenantRepos, ads::*, connectors::AdAccountLimits},
    usecases::{
        Deps,
        connector::{adapter_public, open_credential},
        content::delivery::subject_of,
        materials::{files, gate},
        studio::chain,
    },
};
use jt_capability::{Capability, CapabilityId, StoredStatus};
use jt_connector::provider_for_kind;
use jt_studio::MaterialId;
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

const QUESTIONS: [&str; 3] = ["FULL_NAME", "EMAIL", "PHONE"];
/// Targeting a country of the European Union needs the payer and the beneficiary named (DSA):
/// not in this version.
const EU: [&str; 27] = [
    "AT", "BE", "BG", "HR", "CY", "CZ", "DK", "EE", "FI", "FR", "DE", "GR", "HU", "IE", "IT", "LV",
    "LT", "LU", "MT", "NL", "PL", "PT", "RO", "SK", "SI", "ES", "SE",
];
/// The longest name of an ad. How long an ad's texts may be is its platform's
/// ([`platform::rules`]).
pub const MAX_AD_NAME: usize = 100;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanInput {
    pub campaign_id: Uuid,
    pub claim_token: String,
    pub request_key: String,
    pub plan: CampaignPlan,
}

fn malformed(field: &str, reason: &str) -> AppError {
    AppError::validation(reason, json!({"field": field, "reason": reason}))
}

fn https(url: &str, field: &str) -> Result<(), AppError> {
    match url::Url::parse(url) {
        Ok(u) if u.scheme() == "https" && u.host_str().is_some() => Ok(()),
        _ => Err(malformed(field, "an_https_address")),
    }
}

fn length(value: &str, field: &str, max: usize) -> Result<(), AppError> {
    let n = value.trim().chars().count();
    if n == 0 || n > max {
        return Err(malformed(field, &format!("1_to_{max}_characters")));
    }
    Ok(())
}

/// A field the platform does not take was given.
fn not_taken(field: &str) -> AppError {
    malformed(field, "field_not_for_this_platform")
}

/// A text the platform takes at most `rule` characters of, or does not take at all.
fn text(value: &str, field: &str, rule: Option<usize>) -> Result<(), AppError> {
    match rule {
        Some(max) => length(value, field, max),
        None if value.trim().is_empty() => Ok(()),
        None => Err(not_taken(field)),
    }
}

/// A list of texts the platform takes as `rule` says, or does not take at all. No text twice:
/// a platform that shows a few of them at a time refuses a list that repeats itself.
fn texts(values: &[String], field: &str, rule: Option<TextList>) -> Result<(), AppError> {
    let Some(rule) = rule else {
        return if values.is_empty() {
            Ok(())
        } else {
            Err(not_taken(field))
        };
    };
    if values.len() < rule.min || values.len() > rule.max {
        return Err(malformed(
            field,
            &format!("{}_to_{}_items", rule.min, rule.max),
        ));
    }
    for (n, value) in values.iter().enumerate() {
        length(value, &format!("{field}[{n}]"), rule.chars)?;
        let same = |other: &String| other.trim().to_lowercase() == value.trim().to_lowercase();
        if values[..n].iter().any(same) {
            return Err(malformed(&format!("{field}[{n}]"), "given_twice"));
        }
    }
    Ok(())
}

/// An `https` address, or the finding that it is not one.
fn https_opt(url: &Option<String>, field: &str) -> Result<(), AppError> {
    match url {
        Some(url) => https(url, field),
        None => Ok(()),
    }
}

/// One ad's shape on its platform, as `ads[n]` or as the ad of a move. What the ad must be for
/// its campaign's result and destination is [`ad_fits`].
pub(crate) fn ad_shape(ad: &PlanAd, at: &str, rules: &PlatformRules) -> Result<(), AppError> {
    length(&ad.name, &format!("{at}.name"), MAX_AD_NAME)?;
    if !rules.formats.contains(&ad.format) {
        return Err(malformed(
            &format!("{at}.format"),
            "format_not_for_this_platform",
        ));
    }
    let existing = ad.format == AdFormat::ExistingPost;
    // A post that runs as it is says what it already says.
    if existing {
        for (given, field) in [
            (!ad.primary_text.trim().is_empty(), "primary_text"),
            (!ad.headline.trim().is_empty(), "headline"),
            (ad.description.is_some(), "description"),
        ] {
            if given {
                return Err(malformed(
                    &format!("{at}.{field}"),
                    "an_existing_post_says_its_own",
                ));
            }
        }
    } else {
        text(
            &ad.primary_text,
            &format!("{at}.primary_text"),
            rules.primary_text,
        )?;
    }
    if rules.no_emoji && platform::has_emoji(&ad.primary_text) {
        return Err(malformed(&format!("{at}.primary_text"), "no_emoji"));
    }
    if rules.no_link && platform::has_link(&ad.primary_text) {
        return Err(malformed(&format!("{at}.primary_text"), "no_link"));
    }
    // An image ad's headline is its own; a video's and a carousel's may be left out.
    match ad.format {
        AdFormat::Image if !rules.brand => {
            text(&ad.headline, &format!("{at}.headline"), rules.headline)?
        }
        AdFormat::Video | AdFormat::Carousel if !ad.headline.trim().is_empty() => {
            text(&ad.headline, &format!("{at}.headline"), rules.headline)?
        }
        _ => {}
    }
    match (&ad.description, rules.description) {
        (Some(description), Some(max)) => {
            length(description, &format!("{at}.description"), max)?;
        }
        (Some(_), None) => return Err(not_taken(&format!("{at}.description"))),
        (None, _) => {}
    }
    let none_of = |given: bool, field: &str| -> Result<(), AppError> {
        if given {
            Err(malformed(&format!("{at}.{field}"), "not_for_this_format"))
        } else {
            Ok(())
        }
    };
    match ad.format {
        AdFormat::Image => {
            if rules.image {
                // A search ad shows none (the platform that takes keywords has them).
                let least = usize::from(rules.keywords.is_none());
                if ad.material_ids.len() < least || ad.material_ids.len() > rules.max_images {
                    let reason = if rules.max_images == 1 {
                        "one_image".to_owned()
                    } else {
                        format!("0_to_{}_images", rules.max_images)
                    };
                    return Err(malformed(&format!("{at}.material_ids"), &reason));
                }
            } else if !ad.material_ids.is_empty() {
                return Err(not_taken(&format!("{at}.material_ids")));
            }
            none_of(ad.thumbnail.is_some(), "thumbnail")?;
            none_of(!ad.cards.is_empty(), "cards")?;
            none_of(ad.source_post.is_some(), "source_post")?;
        }
        AdFormat::Video => {
            if ad.material_ids.len() != 1 {
                return Err(malformed(&format!("{at}.material_ids"), "one_video"));
            }
            if ad.thumbnail.is_some() && !rules.video_thumbnail {
                return Err(not_taken(&format!("{at}.thumbnail")));
            }
            none_of(!ad.cards.is_empty(), "cards")?;
            none_of(ad.source_post.is_some(), "source_post")?;
        }
        AdFormat::Carousel => {
            let (least, most) = rules.cards;
            if ad.cards.len() < least || ad.cards.len() > most {
                return Err(malformed(
                    &format!("{at}.cards"),
                    &format!("{least}_to_{most}_cards"),
                ));
            }
            for (n, card) in ad.cards.iter().enumerate() {
                let at = format!("{at}.cards[{n}]");
                match rules.card_headline {
                    Some(max) => length(&card.headline, &format!("{at}.headline"), max)?,
                    None if !card.headline.trim().is_empty() => {
                        return Err(not_taken(&format!("{at}.headline")));
                    }
                    None => {}
                }
                if card.url.is_some() && !rules.card_links {
                    return Err(not_taken(&format!("{at}.url")));
                }
                match (&card.description, rules.description) {
                    (Some(d), Some(max)) => length(d, &format!("{at}.description"), max)?,
                    (Some(_), None) => return Err(not_taken(&format!("{at}.description"))),
                    (None, _) => {}
                }
                https_opt(&card.url, &format!("{at}.url"))?;
            }
            none_of(!ad.material_ids.is_empty(), "material_ids")?;
            none_of(ad.thumbnail.is_some(), "thumbnail")?;
            none_of(ad.source_post.is_some(), "source_post")?;
        }
        AdFormat::ExistingPost => {
            let Some(post) = &ad.source_post else {
                return Err(malformed(
                    &format!("{at}.source_post"),
                    "required_for_this_format",
                ));
            };
            let id = post.post_id.trim();
            if id.is_empty()
                || id.len() > 100
                || !id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '-'))
            {
                return Err(malformed(
                    &format!("{at}.source_post.post_id"),
                    "the_platforms_post_id",
                ));
            }
            none_of(!ad.material_ids.is_empty(), "material_ids")?;
            none_of(ad.thumbnail.is_some(), "thumbnail")?;
            none_of(!ad.cards.is_empty(), "cards")?;
        }
    }
    // Whether an ad has a button is its campaign's ([`ad_fits`]): a website ad has one, a
    // messages campaign's is the app's, an ad with no link has none.
    if rules.calls_to_action.is_empty() {
        if !ad.call_to_action.is_empty() {
            return Err(not_taken(&format!("{at}.call_to_action")));
        }
    } else {
        let listed = rules.calls_to_action.contains(&ad.call_to_action.as_str());
        let left_out = ad.call_to_action.is_empty();
        if !listed && !left_out {
            return Err(malformed(
                &format!("{at}.call_to_action"),
                "a_listed_call_to_action",
            ));
        }
    }
    match (ad.page, rules.page_kind) {
        (None, Some(_)) => {
            return Err(malformed(
                &format!("{at}.page"),
                "required_on_this_platform",
            ));
        }
        (Some(_), None) => return Err(not_taken(&format!("{at}.page"))),
        _ => {}
    }
    if ad.instagram.is_some() && !rules.instagram {
        return Err(not_taken(&format!("{at}.instagram")));
    }
    if rules.brand {
        if !ad.business_name.is_empty() {
            length(
                &ad.business_name,
                &format!("{at}.business_name"),
                MAX_BUSINESS_NAME,
            )?;
        }
        if ad.long_headlines.len() > MAX_LONG_HEADLINES {
            return Err(malformed(
                &format!("{at}.long_headlines"),
                &format!("1_to_{MAX_LONG_HEADLINES}_items"),
            ));
        }
        for (n, line) in ad.long_headlines.iter().enumerate() {
            length(
                line,
                &format!("{at}.long_headlines[{n}]"),
                MAX_LONG_HEADLINE,
            )?;
        }
    } else {
        for (given, field) in [
            (!ad.business_name.is_empty(), "business_name"),
            (ad.logo.is_some(), "logo"),
            (!ad.long_headlines.is_empty(), "long_headlines"),
        ] {
            if given {
                return Err(not_taken(&format!("{at}.{field}")));
            }
        }
    }
    // Empty lists are a brand ad's own matter ([`google_fits`]); given ones hold the rule.
    if !(rules.brand && ad.headlines.is_empty()) {
        texts(&ad.headlines, &format!("{at}.headlines"), rules.headlines)?;
    }
    if !(rules.brand && ad.descriptions.is_empty()) {
        texts(
            &ad.descriptions,
            &format!("{at}.descriptions"),
            rules.descriptions,
        )?;
    }
    Ok(())
}

/// A Google ad's business name at most (Demand Gen's `business_name`).
pub const MAX_BUSINESS_NAME: usize = 25;
/// The most long headlines of a Google ad, and their length.
pub const MAX_LONG_HEADLINES: usize = 5;
pub const MAX_LONG_HEADLINE: usize = 90;

/// What a Google ad must be for its campaign's kind: a search ad is its headlines and
/// descriptions alone; a Demand Gen ad and a Performance Max asset group carry the business name
/// and the logo, and each format its own texts.
fn google_fits(ad: &PlanAd, at: &str, p: &CampaignPlan) -> Result<(), AppError> {
    let wrong = |field: &str, reason: &str| Err(malformed(&format!("{at}.{field}"), reason));
    let count = |field: &str, list: &[String], least: usize, most: usize| {
        if list.len() < least || list.len() > most {
            Err(malformed(
                &format!("{at}.{field}"),
                &format!("{least}_to_{most}_items"),
            ))
        } else {
            Ok(())
        }
    };
    let none = |given: bool, field: &str| -> Result<(), AppError> {
        if given {
            Err(malformed(
                &format!("{at}.{field}"),
                "not_for_this_campaign_type",
            ))
        } else {
            Ok(())
        }
    };
    // A carousel's own headline and description: no other Google ad has them.
    let card_texts = || -> Result<(), AppError> {
        none(!ad.headline.trim().is_empty(), "headline")?;
        none(ad.description.is_some(), "description")
    };
    match p.campaign_type() {
        PlanCampaignType::Search => {
            if ad.format != AdFormat::Image {
                return wrong("format", "a_search_ad_is_text_only");
            }
            none(!ad.material_ids.is_empty(), "material_ids")?;
            none(!ad.business_name.is_empty(), "business_name")?;
            none(ad.logo.is_some(), "logo")?;
            none(!ad.long_headlines.is_empty(), "long_headlines")?;
            none(!ad.call_to_action.is_empty(), "call_to_action")?;
            card_texts()?;
            count("headlines", &ad.headlines, 3, 15)?;
            count("descriptions", &ad.descriptions, 2, 4)?;
        }
        kind => {
            if ad.business_name.trim().is_empty() {
                return wrong("business_name", "required_for_this_campaign_type");
            }
            if ad.logo.is_none() {
                return wrong("logo", "required_for_this_campaign_type");
            }
            let pmax = kind == PlanCampaignType::PerformanceMax;
            if pmax && ad.format != AdFormat::Image {
                return wrong(
                    "format",
                    "a_performance_max_asset_group_is_images_and_texts",
                );
            }
            match ad.format {
                AdFormat::Image if pmax => {
                    if ad.material_ids.len() < 2 {
                        return wrong("material_ids", "a_1.91:1_and_a_1:1_image_at_least");
                    }
                    card_texts()?;
                    count("headlines", &ad.headlines, 3, 15)?;
                    count("long_headlines", &ad.long_headlines, 1, 5)?;
                    count("descriptions", &ad.descriptions, 2, 5)?;
                }
                AdFormat::Image => {
                    if ad.material_ids.is_empty() {
                        return wrong("material_ids", "1_to_20_images");
                    }
                    card_texts()?;
                    none(!ad.long_headlines.is_empty(), "long_headlines")?;
                    count("headlines", &ad.headlines, 1, 5)?;
                    count("descriptions", &ad.descriptions, 1, 5)?;
                }
                AdFormat::Video => {
                    card_texts()?;
                    count("headlines", &ad.headlines, 1, 5)?;
                    count("long_headlines", &ad.long_headlines, 1, 5)?;
                    count("descriptions", &ad.descriptions, 1, 5)?;
                }
                AdFormat::Carousel => {
                    if ad.headline.trim().is_empty() {
                        return wrong("headline", "required_for_this_format");
                    }
                    if ad
                        .description
                        .as_deref()
                        .is_none_or(|d| d.trim().is_empty())
                    {
                        return wrong("description", "required_for_this_format");
                    }
                    none(!ad.headlines.is_empty(), "headlines")?;
                    none(!ad.descriptions.is_empty(), "descriptions")?;
                    none(!ad.long_headlines.is_empty(), "long_headlines")?;
                    for (n, card) in ad.cards.iter().enumerate() {
                        if card.headline.trim().is_empty() {
                            return wrong(&format!("cards[{n}].headline"), "1_to_40_characters");
                        }
                    }
                }
                AdFormat::ExistingPost => return wrong("format", "format_not_for_this_platform"),
            }
        }
    }
    Ok(())
}

/// What an ad must be for its campaign's result and destination: a video views campaign shows
/// a video; a carousel leads to a website; a messages campaign's button is the app's and one on
/// Instagram speaks as an Instagram account; an ad with no link has no button.
pub(crate) fn ad_fits(
    ad: &PlanAd,
    at: &str,
    p: &CampaignPlan,
    rules: &PlatformRules,
) -> Result<(), AppError> {
    let wrong = |field: &str, reason: &str| Err(malformed(&format!("{at}.{field}"), reason));
    if p.result == AdResult::VideoViews
        && !matches!(ad.format, AdFormat::Video | AdFormat::ExistingPost)
    {
        return wrong("format", "video_views_need_a_video");
    }
    if ad.format == AdFormat::Carousel && !matches!(p.destination, Destination::Website { .. }) {
        return wrong("format", "a_carousel_leads_to_a_website");
    }
    if ad.format == AdFormat::ExistingPost && p.result == AdResult::LeadForm {
        return wrong("format", "not_with_a_lead_form");
    }
    if rules.platform == AdsPlatform::X && ad.format != AdFormat::ExistingPost {
        if p.destination == Destination::NoLink {
            return wrong("format", "an_x_ad_with_media_leads_to_a_website");
        }
        if ad.headline.trim().is_empty() {
            return wrong("headline", "required_on_this_platform");
        }
    }
    if rules.platform == AdsPlatform::Google {
        google_fits(ad, at, p)?;
    }
    if rules.one_format && p.ads.first().is_some_and(|first| first.format != ad.format) {
        return wrong("format", "one_format_per_campaign_on_this_platform");
    }
    // TikTok shows images and Spark Ads on TikTok itself only; a video may run on its networks.
    if rules.platform == AdsPlatform::Tiktok
        && ad.format != AdFormat::Video
        && let PlanPlacements::Platforms { platforms, .. } = &p.placements
        && platforms.iter().any(|x| x != "tiktok")
    {
        return wrong("format", "shown_on_tiktok_itself_only");
    }
    if ad.cards.iter().any(|c| c.url.is_some())
        && !matches!(p.destination, Destination::Website { .. })
    {
        return wrong("cards", "a_cards_link_needs_a_website_campaign");
    }
    match &p.destination {
        Destination::Messages { apps, .. } => {
            if !ad.call_to_action.is_empty() {
                return wrong("call_to_action", "the_messages_app_is_the_button");
            }
            if apps.iter().any(|a| a == "instagram") && ad.instagram.is_none() {
                return wrong("instagram", "required_for_instagram_messages");
            }
        }
        Destination::NoLink => {
            if !ad.call_to_action.is_empty() {
                return wrong("call_to_action", "an_ad_without_a_link_has_no_button");
            }
        }
        Destination::Website { .. } | Destination::LeadForm { .. } => {
            // Only a Meta post that runs as it is may lead somewhere without a button.
            // Google's button is optional (a search ad has none).
            let exempt = (ad.format == AdFormat::ExistingPost
                && rules.platform == AdsPlatform::Meta)
                || rules.platform == AdsPlatform::Google;
            if ad.call_to_action.is_empty() && !exempt && !rules.calls_to_action.is_empty() {
                return wrong("call_to_action", "a_listed_call_to_action");
            }
        }
    }
    Ok(())
}

/// Whether two ads say the same: every text, the image, the account they speak as and the call
/// to action are equal (texts compared trimmed; names and hypotheses are not what an ad says).
fn says_the_same(a: &PlanAd, b: &PlanAd) -> bool {
    let trimmed = |list: &[String]| -> Vec<String> {
        list.iter().map(|text| text.trim().to_owned()).collect()
    };
    a.primary_text.trim() == b.primary_text.trim()
        && a.format == b.format
        && a.cards == b.cards
        && a.source_post == b.source_post
        && a.thumbnail == b.thumbnail
        && a.headline.trim() == b.headline.trim()
        && a.description.as_deref().map(str::trim) == b.description.as_deref().map(str::trim)
        && a.call_to_action == b.call_to_action
        && a.material_ids == b.material_ids
        && a.page == b.page
        && a.instagram == b.instagram
        && trimmed(&a.headlines) == trimmed(&b.headlines)
        && trimmed(&a.descriptions) == trimmed(&b.descriptions)
}

/// On a platform that knows an ad only by what it says ([`PlatformRules::distinct_ads`]), `ad`
/// (named `at`) must not say the same as any of `others`.
pub(crate) fn distinct<'a>(
    ad: &PlanAd,
    others: impl IntoIterator<Item = &'a PlanAd>,
    at: &str,
    rules: &PlatformRules,
) -> Result<(), AppError> {
    if rules.distinct_ads && others.into_iter().any(|other| says_the_same(ad, other)) {
        return Err(malformed(at, "same_as_another_ad"));
    }
    Ok(())
}

/// What of the plan itself its platform does not take.
fn platform_shape(p: &CampaignPlan, rules: &PlatformRules) -> Result<(), AppError> {
    let a = &p.audience;
    if !rules.audience_places_and_interests {
        for (given, field) in [
            (!a.regions.is_empty(), "audience.regions"),
            (!a.cities.is_empty(), "audience.cities"),
            (!a.interests.is_empty(), "audience.interests"),
        ] {
            if given {
                return Err(not_taken(field));
            }
        }
    }
    if a.broad && !rules.broad_audience {
        return Err(not_taken("audience.broad"));
    }
    if !rules.audience_age_and_gender {
        if a.age_min != 18 || a.age_max != 65 {
            return Err(not_taken("audience.age_min"));
        }
        if !a.genders.is_empty() {
            return Err(not_taken("audience.genders"));
        }
    }
    if p.placements != PlanPlacements::Automatic && !rules.placements {
        return Err(not_taken("placements"));
    }
    if let PlanPlacements::Platforms {
        positions, devices, ..
    } = &p.placements
        && (!positions.is_empty() || !devices.is_empty())
        && !rules.positions
    {
        return Err(not_taken("placements.positions"));
    }
    if !rules.results.contains(&p.result) {
        return Err(not_taken("result"));
    }
    if !rules.audience_more
        && (!a.locales.is_empty()
            || !a.places.is_empty()
            || !a.zips.is_empty()
            || !a.excluded_regions.is_empty()
            || !a.excluded_cities.is_empty()
            || !a.behaviors.is_empty()
            || !a.excluded_interests.is_empty()
            || !a.custom_audiences.is_empty()
            || !a.excluded_custom_audiences.is_empty())
    {
        return Err(not_taken("audience"));
    }
    if !rules.bidding_and_schedule {
        for (given, field) in [
            (p.bid.is_some(), "bid"),
            (!p.schedule.is_empty(), "schedule"),
            (p.frequency.is_some(), "frequency"),
        ] {
            if given {
                return Err(not_taken(field));
            }
        }
    }

    let google = rules.platform == AdsPlatform::Google;
    if p.campaign_type.is_some() && !google {
        return Err(not_taken("campaign_type"));
    }
    let search = p.campaign_type() == PlanCampaignType::Search;
    if google && !search {
        if !p.keywords.is_empty() {
            return Err(malformed("keywords", "not_for_this_campaign_type"));
        }
    } else {
        texts(&p.keywords, "keywords", rules.keywords)?;
    }
    if google {
        let kind = p.campaign_type();
        if kind != PlanCampaignType::DemandGen && p.placements != PlanPlacements::Automatic {
            return Err(malformed("placements", "not_for_this_campaign_type"));
        }
        let takes = match kind {
            PlanCampaignType::Search => &[AdResult::LinkClick][..],
            PlanCampaignType::DemandGen => &[AdResult::LinkClick, AdResult::Conversions][..],
            PlanCampaignType::PerformanceMax => &[AdResult::Conversions][..],
        };
        if !takes.contains(&p.result) {
            return Err(malformed("result", "not_for_this_campaign_type"));
        }
        // Google counts the conversions the ad account's own goals name: no pixel is named.
        if let Destination::Website {
            conversion: Some(_),
            ..
        } = &p.destination
        {
            return Err(not_taken("destination.conversion"));
        }
    }
    for (n, keyword) in p.keywords.iter().enumerate() {
        if keyword.split_whitespace().count() > MAX_KEYWORD_WORDS
            || keyword.chars().any(char::is_control)
        {
            return Err(malformed(
                &format!("keywords[{n}]"),
                "at_most_10_words_on_one_line",
            ));
        }
    }
    Ok(())
}

/// The plan's shape against the campaign it is for and the platform of its ad account (`rules`;
/// `None` when the plan names no ad account at all: then only what every platform shares is
/// looked at, and the account is what holds the plan), before anything is read.
fn shape(c: &AdCampaign, p: &CampaignPlan, rules: Option<&PlatformRules>) -> Result<(), AppError> {
    if p.ads.is_empty() || p.ads.len() > MAX_ADS {
        return Err(malformed("ads", "1_to_6_ads"));
    }
    if let Some(rules) = rules {
        for (n, ad) in p.ads.iter().enumerate() {
            let at = format!("ads[{n}]");
            ad_shape(ad, &at, rules)?;
            ad_fits(ad, &at, p, rules)?;
            distinct(ad, &p.ads[..n], &at, rules)?;
        }
    }
    if p.stop_rule
        .is_some_and(|r| r.max_cost_per_result_minor <= 0 || r.after_spend_minor <= 0)
    {
        return Err(malformed("stop_rule", "positive_amounts"));
    }
    length(&p.summary, "summary", MAX_TEXT_CHARS)?;
    length(&p.audience_summary, "audience_summary", MAX_TEXT_CHARS)?;
    let a = &p.audience;
    if a.countries.is_empty()
        || a.countries.len() > 25
        || a.countries
            .iter()
            .any(|c| c.len() != 2 || !c.chars().all(|ch| ch.is_ascii_uppercase()))
    {
        return Err(malformed(
            "audience.countries",
            "1_to_25_two_letter_country_codes",
        ));
    }
    if a.age_min < 18 || a.age_max > 65 || a.age_min > a.age_max {
        return Err(malformed("audience.age_min", "18_to_65"));
    }
    // A broad audience (Meta's Advantage+ audience) takes a lower age of 18 to 25 and no upper
    // age below 65: the provider finds the people itself. A narrower age range is not broad.
    if a.broad && (a.age_min > 25 || a.age_max != 65) {
        return Err(malformed(
            "audience.broad",
            "a_broad_audience_is_18_to_25_and_up_to_65",
        ));
    }
    if a.genders.iter().any(|g| !matches!(g, 1 | 2)) || a.genders.len() > 2 {
        return Err(malformed("audience.genders", "1_men_2_women"));
    }
    if a.interests.len() > 25 || a.regions.len() > 50 || a.cities.len() > 50 {
        return Err(malformed("audience.interests", "too_many"));
    }
    if let PlanPlacements::Platforms {
        platforms,
        positions,
        devices,
    } = &p.placements
    {
        let named = |x: &str| match rules {
            Some(rules) => rules.platform_names.contains(&x),
            None => platform::all_rules()
                .iter()
                .any(|r| r.platform_names.contains(&x)),
        };
        // A platform that takes no placements says so itself ([`platform_shape`]).
        let takes = rules.is_none_or(|r| r.placements);
        if takes && (platforms.is_empty() || platforms.iter().any(|x| !named(x))) {
            return Err(malformed("placements.platforms", "a_listed_platform"));
        }
        if platforms.iter().all(|x| x == "audience_network") {
            return Err(malformed(
                "placements.platforms",
                "audience_network_not_alone",
            ));
        }
        for (n, position) in positions.iter().enumerate() {
            match platform::META_POSITIONS
                .iter()
                .find(|(name, ..)| *name == position.as_str())
            {
                None => {
                    return Err(malformed(
                        &format!("placements.positions[{n}]"),
                        "a_listed_position",
                    ));
                }
                Some((_, of, _)) if !platforms.iter().any(|x| x == of) => {
                    return Err(malformed(
                        &format!("placements.positions[{n}]"),
                        "its_platform_is_not_in_platforms",
                    ));
                }
                _ => {}
            }
        }
        if devices.len() > 2
            || devices
                .iter()
                .any(|d| !matches!(d.as_str(), "mobile" | "desktop"))
        {
            return Err(malformed("placements.devices", "mobile_or_desktop"));
        }
    }
    if let Some(bid) = &p.bid {
        match (bid.strategy.as_str(), bid.amount_minor) {
            ("lowest_cost", None) => {}
            ("cost_cap" | "bid_cap", Some(amount)) if amount > 0 && amount <= c.budget_minor => {}
            ("lowest_cost", Some(_)) => {
                return Err(malformed("bid.amount_minor", "none_for_lowest_cost"));
            }
            ("cost_cap" | "bid_cap", _) => {
                return Err(malformed(
                    "bid.amount_minor",
                    "positive_and_within_the_budget",
                ));
            }
            _ => return Err(malformed("bid.strategy", "lowest_cost_cost_cap_or_bid_cap")),
        }
    }
    if p.schedule.len() > 28 {
        return Err(malformed("schedule", "at_most_28_entries"));
    }
    for (n, h) in p.schedule.iter().enumerate() {
        let at = format!("schedule[{n}]");
        let mut days = h.days.clone();
        days.sort_unstable();
        days.dedup();
        if h.days.is_empty() || days.len() != h.days.len() || days.iter().any(|d| *d > 6) {
            return Err(malformed(
                &format!("{at}.days"),
                "0_sunday_to_6_saturday_once_each",
            ));
        }
        if h.start_minute % 60 != 0
            || h.end_minute % 60 != 0
            || h.start_minute >= h.end_minute
            || h.end_minute > 1440
        {
            return Err(malformed(
                &at,
                "whole_hours_start_before_end_within_the_day",
            ));
        }
    }
    if let Some(f) = &p.frequency {
        if p.result != AdResult::Reach {
            return Err(malformed("frequency", "reach_campaigns_only"));
        }
        if !(1..=90).contains(&f.max_impressions) || !(1..=90).contains(&f.every_days) {
            return Err(malformed("frequency", "1_to_90"));
        }
    }
    if !p.schedule.is_empty()
        && !matches!(
            p.bid.as_ref().map(|b| b.strategy.as_str()),
            None | Some("lowest_cost")
        )
    {
        return Err(malformed(
            "schedule",
            "a_schedule_with_the_lowest_cost_bid_only",
        ));
    }
    let coords = |value: &str, bound: f64| {
        value
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && v.abs() <= bound)
    };
    if a.places.len() > 200 {
        return Err(malformed("audience.places", "at_most_200"));
    }
    for (n, place) in a.places.iter().enumerate() {
        if coords(&place.latitude, 90.0).is_none()
            || coords(&place.longitude, 180.0).is_none()
            || !(1..=80).contains(&place.radius_km)
        {
            return Err(malformed(
                &format!("audience.places[{n}]"),
                "latitude_longitude_and_1_to_80_km",
            ));
        }
    }
    for (list, field) in [
        (a.zips.len(), "audience.zips"),
        (a.excluded_regions.len(), "audience.excluded_regions"),
        (a.excluded_cities.len(), "audience.excluded_cities"),
        (a.behaviors.len(), "audience.behaviors"),
        (a.excluded_interests.len(), "audience.excluded_interests"),
        (a.custom_audiences.len(), "audience.custom_audiences"),
        (
            a.excluded_custom_audiences.len(),
            "audience.excluded_custom_audiences",
        ),
        (a.locales.len(), "audience.locales"),
    ] {
        if list > 200 {
            return Err(malformed(field, "too_many"));
        }
    }
    if a.custom_audiences
        .iter()
        .chain(&a.excluded_custom_audiences)
        .any(|id| id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()))
    {
        return Err(malformed(
            "audience.custom_audiences",
            "the_audiences_numeric_id",
        ));
    }
    match (&p.result, &p.destination) {
        (
            AdResult::LinkClick,
            Destination::Website {
                url,
                conversion: None,
            },
        ) => https(url, "destination.url")?,
        (
            AdResult::Conversions,
            Destination::Website {
                url,
                conversion: None,
            },
        ) if rules.is_some_and(|r| r.platform == AdsPlatform::Google) => {
            https(url, "destination.url")?
        }
        (
            AdResult::Conversions,
            Destination::Website {
                url,
                conversion: Some(conversion),
            },
        ) => {
            https(url, "destination.url")?;
            let id = conversion.pixel_id.trim();
            if id.is_empty() || id.len() > 32 || !id.chars().all(|c| c.is_ascii_digit()) {
                return Err(malformed(
                    "destination.conversion.pixel_id",
                    "the_pixels_numeric_id",
                ));
            }
        }
        (
            AdResult::Reach | AdResult::VideoViews | AdResult::PostEngagement,
            Destination::Website {
                url,
                conversion: None,
            },
        ) => https(url, "destination.url")?,
        (
            AdResult::Reach | AdResult::VideoViews | AdResult::PostEngagement,
            Destination::NoLink,
        ) => {}
        (AdResult::Messages, Destination::Messages { apps, .. }) => {
            let mut seen = apps.clone();
            seen.sort();
            seen.dedup();
            if apps.is_empty()
                || seen.len() != apps.len()
                || apps
                    .iter()
                    .any(|a| !matches!(a.as_str(), "messenger" | "instagram" | "whatsapp"))
            {
                return Err(malformed(
                    "destination.apps",
                    "messenger_instagram_or_whatsapp_once_each",
                ));
            }
        }
        (
            AdResult::LeadForm,
            Destination::LeadForm {
                name,
                questions,
                privacy_policy_url,
                thank_you_url,
                ..
            },
        ) => {
            length(name, "destination.name", MAX_AD_NAME)?;
            if questions.is_empty() || questions.iter().any(|q| !QUESTIONS.contains(&q.as_str())) {
                return Err(malformed("destination.questions", "full_name_email_phone"));
            }
            https(privacy_policy_url, "destination.privacy_policy_url")?;
            https(thank_you_url, "destination.thank_you_url")?;
        }
        _ => return Err(malformed("destination", "the_results_own_destination")),
    }
    let run = p.end_at - c.start_at;
    if run < MIN_RUN || run > MAX_RUN {
        return Err(malformed("end_at", "24_hours_to_90_days_after_the_start"));
    }
    if c.end_at.is_some_and(|end| end != p.end_at) {
        return Err(malformed("end_at", "the_campaigns_own_end"));
    }
    rules.map_or(Ok(()), |rules| platform_shape(p, rules))
}

/// A live capability of `kind`, or the finding that it is not one.
async fn live(
    r: &mut dyn TenantRepos,
    id: CapabilityId,
    kind: &str,
    field: &str,
    findings: &mut Vec<Value>,
) -> Result<Option<Capability>, AppError> {
    match r.capabilities().find(id).await? {
        Some(c) if c.kind_key == kind && c.status != StoredStatus::Retired => Ok(Some(c)),
        _ => {
            findings.push(json!({"field": field, "reason": format!("not_a_live_{kind}")}));
            Ok(None)
        }
    }
}

/// What holds one ad of a plan: the account it speaks as, where its platform's ad has one (live,
/// and in a group of the ad account when the account is in one), its hypothesis, its image
/// where it shows one (live, an image, free to be shared) and its texts (the truth check), as for
/// a post (B10). An ad without an image is checked on its texts alone.
pub(crate) async fn ad_findings(
    r: &mut dyn TenantRepos,
    ad: &PlanAd,
    at: &str,
    account: CapabilityId,
    rules: &PlatformRules,
    hypotheses: &[jt_strategy::Hypothesis],
    now: OffsetDateTime,
) -> Result<Vec<Value>, AppError> {
    let mut findings = Vec::new();
    let groups: Vec<Vec<CapabilityId>> = r
        .capability_groups()
        .list()
        .await?
        .into_iter()
        .map(|(_, ids)| ids)
        .filter(|ids| ids.contains(&account))
        .collect();
    let grouped = |id: CapabilityId| groups.is_empty() || groups.iter().any(|g| g.contains(&id));
    let mut identities = Vec::new();
    if let (Some(page), Some(kind)) = (ad.page, rules.page_kind) {
        identities.push((page, kind, format!("{at}.page")));
    }
    if let Some(instagram) = ad.instagram {
        identities.push((instagram, "instagram", format!("{at}.instagram")));
    }
    for (id, kind, field) in identities {
        if live(r, id, kind, &field, &mut findings).await?.is_some() && !grouped(id) {
            findings.push(json!({"field": field, "reason": "not_in_the_ad_accounts_group"}));
        }
    }
    if !hypotheses.iter().any(|h| h.id == ad.hypothesis_id) {
        findings.push(json!({"field": format!("{at}.hypothesis_id"),
            "reason": "hypothesis_not_in_approved_strategy"}));
    }
    let mut shown = Vec::new();
    // Each upload and whether it may be a video: a video ad's first, a carousel's cards.
    let mut uploads: Vec<(MaterialId, bool, String)> = Vec::new();
    match ad.format {
        AdFormat::Image => uploads.extend(
            ad.material_ids
                .iter()
                .map(|id| (*id, false, format!("{at}.material_ids"))),
        ),
        AdFormat::Video => {
            uploads.extend(
                ad.material_ids
                    .iter()
                    .map(|id| (*id, true, format!("{at}.material_ids"))),
            );
            uploads.extend(
                ad.thumbnail
                    .map(|id| (id, false, format!("{at}.thumbnail"))),
            );
        }
        AdFormat::Carousel => uploads.extend(ad.cards.iter().enumerate().map(|(n, c)| {
            (
                c.material_id,
                rules.card_videos,
                format!("{at}.cards[{n}].material_id"),
            )
        })),
        AdFormat::ExistingPost => {}
    }
    uploads.extend(ad.logo.map(|id| (id, false, format!("{at}.logo"))));
    for (id, video_ok, field) in uploads {
        match r.studio_materials().get_material(id).await? {
            Some(m) if m.erased_at.is_some() => findings.push(json!({"field": field,
                "reason": "material_not_found", "material_id": id})),
            Some(m) => {
                let mime = m.mime.trim().to_ascii_lowercase();
                let is_image = mime.starts_with("image/");
                let is_video = mime.starts_with("video/");
                let must_be_video = ad.format == AdFormat::Video && field.ends_with("material_ids");
                if must_be_video && !is_video {
                    findings.push(json!({"field": field, "reason": "not_a_live_video",
                        "material_id": id}));
                } else if is_video && video_ok {
                    if !rules.video_types.contains(&mime.as_str()) {
                        findings.push(json!({"field": field, "reason": "video_type_not_taken",
                            "material_id": id, "takes": rules.video_types}));
                    }
                    shown.push(m);
                } else if is_image && !must_be_video {
                    // An image of a type the platform does not take would only be refused at
                    // the build, after the plan was accepted.
                    if !rules.image_types.is_empty() && !rules.image_types.contains(&mime.as_str())
                    {
                        findings.push(json!({"field": field,
                            "reason": "image_type_not_taken", "material_id": id,
                            "takes": rules.image_types}));
                    }
                    shown.push(m);
                } else {
                    findings.push(json!({"field": field, "reason": "not_a_live_image",
                        "material_id": id}));
                }
            }
            None => findings.push(json!({"field": field,
                "reason": "material_not_found", "material_id": id})),
        }
    }
    if let Some(post) = &ad.source_post {
        let field = format!("{at}.source_post.account");
        match r.capabilities().find(post.account).await? {
            Some(c)
                if rules.post_kinds.contains(&c.kind_key.as_str())
                    && c.status != StoredStatus::Retired =>
            {
                if !grouped(c.id) {
                    findings
                        .push(json!({"field": field, "reason": "not_in_the_ad_accounts_group"}));
                }
                if c.external_id.is_none() {
                    findings.push(json!({"field": field, "reason": "account_has_no_id"}));
                }
            }
            _ => findings.push(json!({"field": field,
                "reason": "not_a_live_account_whose_posts_this_platform_runs",
                "takes": rules.post_kinds})),
        }
    }
    // Everything the ad says, wherever its platform puts it.
    let mut said: Vec<&str> = [ad.primary_text.as_str(), ad.headline.as_str()]
        .into_iter()
        .chain(ad.description.as_deref())
        .chain(ad.headlines.iter().map(String::as_str))
        .chain(ad.descriptions.iter().map(String::as_str))
        .collect();
    said.retain(|text| !text.trim().is_empty());
    let field = if rules.primary_text.is_some() {
        format!("{at}.primary_text")
    } else {
        format!("{at}.headlines")
    };
    let truth = if !shown.is_empty() {
        let subject = subject_of(&shown);
        let (hard, truth) = gate::check_content(r, &shown, &subject, &said, now).await?;
        findings.extend(hard.into_iter().map(|f| {
            json!({"field": format!("{at}.material_ids"), "kind": "material",
                   "reason": f.code, "material_id": f.material_id})
        }));
        truth
    } else if !rules.image || ad.format == AdFormat::ExistingPost {
        gate::check_texts(r, &said, now).await?
    } else {
        Vec::new()
    };
    findings.extend(truth.into_iter().map(|f| {
        json!({"field": field, "kind": "text",
               "reason": f.code.code(), "material_id": f.material_id,
               "olay_id": f.olay_id, "matched": f.matched})
    }));
    Ok(findings)
}

/// What the plan breaks, field by field; empty when it holds.
async fn findings(
    r: &mut dyn TenantRepos,
    c: &AdCampaign,
    p: &CampaignPlan,
    seen: &AccountView,
    now: OffsetDateTime,
) -> Result<Vec<Value>, AppError> {
    let mut out = Vec::new();
    if !p.special_ad_categories.is_empty() {
        out.push(json!({"field": "special_ad_categories",
            "reason": "special_category_not_supported"}));
    }
    if p.audience
        .countries
        .iter()
        .any(|c| EU.contains(&c.as_str()))
    {
        out.push(json!({"field": "audience.countries", "reason": "eu_targeting_needs_payer"}));
    }
    match &seen.account {
        // An ad account of the workspace that cannot be written to says why: a grant without
        // the scope names the scope, so that a person knows to reconnect and what to allow.
        None => out.push(match (seen.unusable.as_deref(), seen.rules) {
            (Some(chain::SCOPE_MISSING), Some(rules)) => json!({"field": "ad_account",
                "reason": chain::SCOPE_MISSING,
                "needs": chain::write_scopes(rules.account_kind)}),
            (Some(why), _) => json!({"field": "ad_account", "reason": why}),
            (None, _) => json!({"field": "ad_account", "reason": "not_a_usable_ad_account"}),
        }),
        Some(account) => {
            if c.account_hint.is_some_and(|hint| hint != account.id) {
                out.push(json!({"field": "ad_account", "reason": "not_the_campaigns_account"}));
            }
            match &seen.limits {
                None => out.push(json!({"field": "ad_account", "reason": "account_unreadable"})),
                Some(limits) => {
                    if limits.currency != c.currency {
                        out.push(json!({"field": "ad_account", "reason": "currency_mismatch",
                            "account_currency": limits.currency, "budget_currency": c.currency}));
                    }
                    // The least the account takes: its least day times the days, and its least
                    // total whatever the length.
                    let days = ((p.end_at - c.start_at).whole_hours() + 23) / 24;
                    let least = limits
                        .min_daily_budget_minor
                        .saturating_mul(days.max(1))
                        .max(limits.min_total_budget_minor);
                    if c.budget_minor < least {
                        out.push(json!({"field": "budget_minor",
                            "reason": "below_the_accounts_minimum", "least": least}));
                    }
                }
            }
        }
    }
    let Some(rules) = seen.rules else {
        // No ad account, so no platform: what an ad may carry cannot be judged.
        return Ok(out);
    };
    // How long the platform lets a campaign run, from when it would really start.
    let run = p.end_at - c.start_at.max(now);
    if run < Duration::hours(rules.min_run_hours) || run > Duration::days(rules.max_run_days) {
        out.push(
            json!({"field": "end_at", "reason": "duration_not_supported",
            "least_hours": rules.min_run_hours, "most_days": rules.max_run_days}),
        );
    }
    if let Destination::LeadForm { page, .. } = &p.destination {
        live(r, *page, "facebook_page", "destination.page", &mut out).await?;
    }
    if let Destination::Messages { page, .. } = &p.destination {
        live(r, *page, "facebook_page", "destination.page", &mut out).await?;
    }
    let version = r
        .strategy()
        .current_approved()
        .await?
        .ok_or_else(AppError::strategy_required)?;
    let hypotheses = r.hypotheses().list(version.id).await?;
    for (n, ad) in p.ads.iter().enumerate() {
        out.extend(
            ad_findings(
                r,
                ad,
                &format!("ads[{n}]"),
                p.ad_account,
                rules,
                &hypotheses,
                now,
            )
            .await?,
        );
    }
    Ok(out)
}

/// What is known of a plan's ad account.
pub(crate) struct AccountView {
    /// Its platform's rules, whenever it is an ad account of the workspace.
    pub rules: Option<&'static PlatformRules>,
    /// The account itself, when it can be written to now.
    pub account: Option<Capability>,
    /// What the provider says of it (currency, smallest budgets), when it answered.
    pub limits: Option<AdAccountLimits>,
    /// Why an ad account of the workspace cannot be written to now (the refusal of
    /// [`chain::capability_access`]).
    pub unusable: Option<String>,
}

/// The ad account `id` as a plan sees it: its platform, the account when it can be written to
/// now, and what the provider says of it. Something that is no ad account at all has none of
/// them.
pub(crate) async fn account_of(
    d: &Deps,
    ctx: &Ctx,
    id: CapabilityId,
) -> Result<AccountView, AppError> {
    const UNAVAILABLE: &str = "capability_unavailable";
    let mut view = AccountView {
        rules: None,
        account: None,
        limits: None,
        unusable: None,
    };
    let (account, sealed) = {
        let mut r = d.uow.tenant(ctx.workspace_id).await?;
        let Some(c) = r.capabilities().find(id).await? else {
            return Ok(view);
        };
        view.rules = platform::rules_of_kind(&c.kind_key);
        if view.rules.is_none() {
            return Ok(view);
        }
        if let Err(e) = chain::capability_access(&c, ctx.now, true) {
            view.unusable = Some(
                e.details["reason"]
                    .as_str()
                    .unwrap_or(UNAVAILABLE)
                    .to_owned(),
            );
            return Ok(view);
        }
        let sealed = r.capabilities().read_sealed(c.id).await?;
        (c, sealed)
    };
    let Some(sealed) = sealed else {
        view.unusable = Some(UNAVAILABLE.to_owned());
        return Ok(view);
    };
    let writer = provider_for_kind(&account.kind_key).and_then(|p| d.connectors.ad_campaigns(p));
    if let (Some(writer), Ok(credential)) = (writer, open_credential(d, ctx.workspace_id, &sealed))
    {
        view.limits = writer
            .account_limits(&credential, &adapter_public(&account))
            .await
            .ok();
    }
    view.account = Some(account);
    Ok(view)
}

/// How the page `plan`'s ads lead to answers now; `None` when they lead to no website or the page
/// could not be asked (a failure of ours is not the page's).
pub(crate) async fn page_behind(
    d: &Deps,
    ws: jt_tenancy::WorkspaceId,
    plan: &CampaignPlan,
    now: OffsetDateTime,
) -> Option<SeenPage> {
    let Destination::Website { url, .. } = &plan.destination else {
        return None;
    };
    let url = url::Url::parse(url).ok()?;
    let look = d.media_fetch.look(ws, &url).await.ok()?;
    Some(SeenPage {
        at: now,
        status: look.status,
        millis: look.millis,
        title: look.title,
    })
}

/// Marks where `plan`'s ads lead, so that whoever counts the site's visits knows the ad that sent
/// them: `utm_source`, `utm_medium` and `utm_campaign` on every address without a source of its
/// own.
fn tag(plan: &mut CampaignPlan, platform: AdsPlatform, campaign: Uuid) {
    let source = match platform {
        AdsPlatform::Meta => "facebook",
        AdsPlatform::Google => "google",
        AdsPlatform::Linkedin => "linkedin",
        AdsPlatform::Tiktok => "tiktok",
        AdsPlatform::X => "x",
    };
    let mark = |address: &mut String| {
        let Ok(mut url) = url::Url::parse(address) else {
            return;
        };
        if url.query_pairs().any(|(k, _)| k == "utm_source") {
            return;
        }
        url.query_pairs_mut()
            .append_pair("utm_source", source)
            .append_pair("utm_medium", "paid")
            .append_pair("utm_campaign", &campaign.simple().to_string()[24..]);
        *address = url.into();
    };
    if let Destination::Website { url, .. } = &mut plan.destination {
        mark(url);
    }
    for url in plan
        .ads
        .iter_mut()
        .flat_map(|a| &mut a.cards)
        .filter_map(|c| c.url.as_mut())
    {
        mark(url);
    }
}

/// `ads.plan_submit`: the claim's agent delivers the campaign's plan. A plan that holds is
/// stored, the campaign's whole budget is held against every limit, and the build starts; one
/// that does not is refused with every finding (`plan_refused`). One plan per campaign: of two
/// arriving together, one is refused (`plan_exists`).
pub async fn plan_submit(d: &Deps, ctx: &Ctx, i: PlanInput) -> Result<AdCampaign, AppError> {
    ctx.require(Permission::AdsWork)?;
    files::key(&i.request_key)?;
    let payload = serde_json::to_value(&i)?;
    {
        let mut r = open_tx(d, ctx, Permission::AdsWork).await?;
        r.strategy()
            .lock_execution_frame()
            .await?
            .ok_or_else(AppError::strategy_required)?;
        if let Some(saved) = r
            .studio()
            .request_replay("ads.plan_submit", &i.request_key, &payload)
            .await?
        {
            let id: Uuid = serde_json::from_value(saved)
                .map_err(|_| AppError::internal("stored plan receipt"))?;
            if let Some(c) = r.ads().get_campaign(id).await? {
                return Ok(c.present(ctx.now));
            }
        }
        let c = r
            .ads()
            .get_campaign(i.campaign_id)
            .await?
            .ok_or_else(|| AppError::not_found("ad campaign"))?;
        live_claim(&c, ctx, &i.claim_token)?;
        let rules = r
            .capabilities()
            .find(i.plan.ad_account)
            .await?
            .and_then(|account| platform::rules_of_kind(&account.kind_key));
        shape(&c, &i.plan, rules)?;
    }
    // What the provider says of the account, and how the page the ads lead to answers: read with
    // no transaction open.
    let seen = account_of(d, ctx, i.plan.ad_account).await?;
    let mut plan = i.plan.clone();
    if let Some(rules) = seen.rules {
        tag(&mut plan, rules.platform, i.campaign_id);
    }
    let landing = page_behind(d, ctx.workspace_id, &plan, ctx.now).await;

    let mut r = open_tx(d, ctx, Permission::AdsWork).await?;
    let mut c = load(r.as_mut(), i.campaign_id, None).await?;
    live_claim(&c, ctx, &i.claim_token)?;
    if c.plan.is_some() {
        return Err(refuse("plan_exists", "the campaign already has its plan"));
    }
    let mut held = findings(r.as_mut(), &c, &i.plan, &seen, ctx.now).await?;
    if let Some(page) = landing.as_ref().filter(|p| p.status >= 400) {
        held.push(
            json!({"field": "destination.url", "reason": "the_page_does_not_open",
            "status": page.status}),
        );
    }
    if !held.is_empty() {
        c.refused = c.refused.saturating_add(1);
        c.refusal = Some(json!(held));
        if c.refused >= MAX_PLAN_REFUSALS {
            c.claim = None;
        }
        let refused = c.refused;
        save(r.as_mut(), ctx, c, "ads.campaign.plan_refused").await?;
        r.commit().await?;
        return Err(AppError {
            code: ErrorCode::Conflict,
            message: "the plan is refused: each finding names its field".into(),
            details: json!({"reason": "plan_refused", "findings": held, "refused": refused}),
        });
    }
    // The whole budget against every limit, then the plan is the campaign's.
    check_money(
        r.as_mut(),
        c.id,
        c.committed_minor(ctx.now),
        seen.account.as_ref(),
        ctx.now,
    )
    .await?;
    c.built = Some(Built {
        account: i.plan.ad_account,
        platform: seen.rules.map(|rules| rules.platform).unwrap_or_default(),
        campaign_id: None,
        adset_id: None,
        form_id: None,
        ads: (0..i.plan.ads.len())
            .map(|index| BuiltAd {
                index,
                status: BuiltAdStatus::InReview,
                feedback: None,
                image_hash: None,
                uploaded: Vec::new(),
                creative_id: None,
                ad_id: None,
                held: false,
                generation: 0,
                replaced_ad_ids: Vec::new(),
                failed: None,
            })
            .collect(),
        activated_at: None,
        failed: None,
        watched_at: None,
        provider_paused: false,
        reach: None,
        page: landing,
    });
    c.end_at = Some(i.plan.end_at);
    c.plan = Some(plan);
    c.claim = None;
    c.refused = 0;
    c.refusal = None;
    let id = c.id;
    save(r.as_mut(), ctx, c, "ads.campaign.planned").await?;
    r.studio()
        .request_receipt("ads.plan_submit", &i.request_key, &payload, &json!(id))
        .await?;
    r.commit().await?;
    // The build is Jeeta's: it goes as far as the provider lets it now, and on from there.
    let _ = build::run(d, ctx.workspace_id, id, ctx.now).await;
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    Ok(r.ads()
        .get_campaign(id)
        .await?
        .ok_or_else(|| AppError::not_found("ad campaign"))?
        .present(ctx.now))
}

/// The longest of each text any platform takes: the bound the schema states. The platform's own
/// bound is in its rules and is what a plan is held against.
fn longest(pick: fn(&PlatformRules) -> Option<usize>) -> usize {
    platform::all_rules()
        .into_iter()
        .filter_map(pick)
        .max()
        .unwrap_or(0)
}

/// The JSON Schema of a list of texts some platform takes.
fn list_schema(pick: fn(&PlatformRules) -> Option<TextList>, description: &str) -> Value {
    let rules: Vec<TextList> = platform::all_rules().into_iter().filter_map(pick).collect();
    json!({"type":"array",
        "maxItems": rules.iter().map(|r| r.max).max().unwrap_or(0),
        "items":{"type":"string","minLength":1,
            "maxLength": rules.iter().map(|r| r.chars).max().unwrap_or(0)},
        "description": description})
}

/// The JSON Schema of a plan's one ad.
pub(crate) fn ad_schema() -> Value {
    let uuid = json!({"type":"string","format":"uuid"});
    json!({"type":"object","additionalProperties":false,
        "required":["name","hypothesis_id"],
        "description":"What an ad carries is its platform's: the campaign's `platforms` (jeeta_ads_campaign_get) say which of these fields the platform of the plan's ad account takes, which formats and results, and how long each text may be. Leave out what it does not take: a field given anyway is refused (field_not_for_this_platform). Meta: page and a format (image: material_ids, primary_text, headline, call_to_action; video: material_ids of one MP4, optional thumbnail, primary_text, optional headline; carousel: cards; existing_post: source_post only, optional call_to_action), description and instagram optional. TikTok: no page and no headline; image (TikTok itself only), video (optional thumbnail), carousel of 2 to 35 images without card texts, existing_post = a Spark Ad of a TikTok video. LinkedIn: one format per campaign; image, video, carousel (cards of 2 to 10 images with headlines of at most 45 characters and their own link), existing_post = a post of the LinkedIn page. X: no call to action; every ad but an existing post has a headline (the card title) and leads to a website; carousel of 2 to 6 images or videos without card texts; existing_post = a published X post, promoted as it is. Google search (keywords): headlines and descriptions only. Google demand_gen and performance_max: business_name and logo always; image (1 to 20 material_ids, each 1.91:1, 1:1, 4:5 or 9:16, at least one 1.91:1 or 1:1; performance_max at least one 1.91:1 and one 1:1) with headlines and descriptions; demand_gen video (one video, sent to YouTube unlisted) with headlines, long_headlines and descriptions; demand_gen carousel (2 to 10 image cards, each with a headline) with headline and description. Google takes no existing_post.",
        "properties":{
            "name":{"type":"string","minLength":1,"maxLength":MAX_AD_NAME},
            "format":{"type":"string","enum":["image","video","carousel","existing_post"],
                "description":"image when left out. Meta, TikTok, LinkedIn and X take all four; Google demand_gen takes image, video and carousel, performance_max and search image only (a search ad has no material)."},
            "material_ids":{"type":"array","items":uuid,"maxItems":platform::all_rules().iter().map(|r| r.max_images).max().unwrap_or(1),
                "description":"Materials of the library that may be shared: one image for an image ad (Google demand_gen and performance_max: 1 to 20 images), one video for a video ad (MP4; TikTok also MOV, MPEG, AVI; Google also MOV, MPEG, AVI, WEBM)."},
            "thumbnail":{"type":["string","null"],"format":"uuid",
                "description":"A video ad's cover image material (Meta, TikTok); the platform picks a frame when left out. LinkedIn and X take none."},
            "cards":{"type":"array","minItems":2,"maxItems":35,"description":"A carousel's cards (Meta 2 to 10, image or video; TikTok 2 to 35 images; LinkedIn 2 to 10 images; X 2 to 6 images or videos; Google demand_gen 2 to 10 images of 1.91:1, 1:1 or 4:5, each with a headline of at most 40 characters). A card's headline is empty where the platform takes none (TikTok, X).",
                "items":{"type":"object","additionalProperties":false,"required":["material_id","headline"],
                    "properties":{"material_id":uuid,
                        "headline":{"type":"string","maxLength":longest(|r| r.headline)},
                        "description":{"type":["string","null"],"maxLength":longest(|r| r.description)},
                        "url":{"type":["string","null"],"format":"uri","pattern":"^https://",
                            "description":"This card's link (Meta, LinkedIn); the campaign's website when left out."}}}},
            "source_post":{"type":["object","null"],"additionalProperties":false,
                "required":["account","post_id"],
                "description":"An existing_post ad's post, run as the ad: on Meta a photo, video, carousel or Reel of an instagram or facebook_page account; on TikTok a video of a tiktok account (Spark Ad); on LinkedIn a post of a linkedin_page; on X a post of an x account. Its texts are the post's own: leave primary_text, headline and description out.",
                "properties":{"account":{"type":"string","format":"uuid",
                        "description":"The capability that published it (instagram, facebook_page, tiktok, linkedin_page or x)."},
                    "post_id":{"type":"string","pattern":"^[A-Za-z0-9_:-]{1,100}$",
                        "description":"The post's id as jeeta_social_own_posts lists it (a LinkedIn post's URN, e.g. urn:li:share:123)."}}},
            "primary_text":{"type":"string","maxLength":longest(|r| r.primary_text)},
            "headline":{"type":"string","maxLength":longest(|r| r.headline)},
            "description":{"type":["string","null"],"maxLength":longest(|r| r.description)},
            "call_to_action":{"type":"string","enum":platform::META_CALLS_TO_ACTION,
                "description":"Required for a website or lead form ad where the platform has buttons (Meta, TikTok, LinkedIn; optional for a Meta existing post); left out on X, for a messages campaign (the app is the button) and for an ad with no link. The platform's own list is in its rules."},
            "page":{"type":["string","null"],"format":"uuid",
                "description":"The capability of the account the ad speaks as: a Facebook Page on Meta."},
            "instagram":{"type":["string","null"],"format":"uuid"},
            "headlines":list_schema(|r| r.headlines,
                "Google's headlines, each at most 30 characters, none twice: search 3 to 15, performance_max 3 to 15, demand_gen image and video 1 to 5; the platform shows a few at a time. No two ads of a Google campaign may say the same."),
            "descriptions":list_schema(|r| r.descriptions,
                "Google's descriptions, each at most 90 characters, none twice: search 2 to 4, performance_max 2 to 5, demand_gen image and video 1 to 5."),
            "long_headlines":{"type":"array","maxItems":5,"items":{"type":"string","minLength":1,"maxLength":90},
                "description":"Google performance_max (1 to 5) and demand_gen video (1 to 5) only."},
            "business_name":{"type":"string","maxLength":MAX_BUSINESS_NAME,
                "description":"Google demand_gen and performance_max: the advertiser's name shown on the ad."},
            "logo":{"type":["string","null"],"format":"uuid",
                "description":"Google demand_gen and performance_max: a square (1:1) logo image material."},
            "hypothesis_id":{"type":"string","format":"uuid",
                "description":"The topic the ad is about: an id of frame.topics in jeeta_strategy_knowledge_get, which every workspace has at least one of."}}})
}

/// The JSON Schema of a plan.
pub(crate) fn plan_schema() -> Value {
    let https = json!({"type":"string","format":"uri","pattern":"^https://"});
    json!({"type":"object","additionalProperties":false,
        "required":["ad_account","result","destination","audience","end_at","ads","summary","audience_summary"],
        "properties":{
            "ad_account":{"type":"string","format":"uuid",
                "description":"The ad account capability the campaign runs on (jeeta_capability_list, group ads). Its kind is the campaign's platform: meta_ads, tiktok_ads, linkedin_ads, x_ads, google_ads."},
            "result":{"type":"string","enum":["link_click","lead_form","reach","video_views","post_engagement","messages","conversions"],
                "description":"What the campaign is for and counts as its result. Every platform takes link_click. reach and video_views (video or existing_post ads only): Meta, TikTok, LinkedIn, X. post_engagement: Meta, LinkedIn, X. conversions (a website with conversion): Meta, TikTok; Google demand_gen and performance_max count the ad account's own conversion goals (a website without conversion). Google: link_click (search, demand_gen) and conversions (demand_gen, performance_max) only. lead_form (a lead_form destination) and messages (a messages destination): Meta. reach, video_views and post_engagement lead to a website or nowhere."},
            "destination":{"oneOf":[
                {"type":"object","additionalProperties":false,"required":["kind","url"],
                 "properties":{"kind":{"const":"website"},"url":https,
                    "conversion":{"type":["object","null"],"additionalProperties":false,
                        "required":["pixel_id","event"],
                        "description":"For a conversions campaign on Meta or TikTok: the platform's pixel and the website event counted. Left out on Google.",
                        "properties":{"pixel_id":{"type":"string","pattern":"^[0-9]{1,32}$"},
                            "event":{"type":"string","enum":["PURCHASE","LEAD","COMPLETE_REGISTRATION","ADD_TO_CART","INITIATED_CHECKOUT","ADD_PAYMENT_INFO","ADD_TO_WISHLIST","CONTENT_VIEW","SEARCH"]}}}}},
                {"type":"object","additionalProperties":false,"required":["kind","page","apps"],
                 "description":"A messages campaign: conversations with the Page in the apps named.",
                 "properties":{"kind":{"const":"messages"},"page":{"type":"string","format":"uuid"},
                    "apps":{"type":"array","minItems":1,"maxItems":3,"uniqueItems":true,
                        "items":{"type":"string","enum":["messenger","instagram","whatsapp"]}}}},
                {"type":"object","additionalProperties":false,"required":["kind"],
                 "description":"No link (reach, video_views, post_engagement): the ad is seen, watched or engaged with where it is shown; it has no call to action.",
                 "properties":{"kind":{"const":"none"}}},
                {"type":"object","additionalProperties":false,
                 "required":["kind","page","name","questions","privacy_policy_url","thank_you_url"],
                 "properties":{"kind":{"const":"lead_form"},"page":{"type":"string","format":"uuid"},
                    "name":{"type":"string","minLength":1,"maxLength":MAX_AD_NAME},
                    "questions":{"type":"array","minItems":1,"items":{"type":"string","enum":QUESTIONS}},
                    "privacy_policy_url":https,"thank_you_url":https}}]},
            "special_ad_categories":{"type":"array","maxItems":0,
                "description":"Must be empty: a special ad category is not supported in this version."},
            "audience":{"type":"object","additionalProperties":false,
                "required":["countries"],
                "properties":{
                    "countries":{"type":"array","minItems":1,"maxItems":25,
                        "items":{"type":"string","pattern":"^[A-Z]{2}$"},
                        "description":"A country of the European Union is refused in this version."},
                    "regions":{"type":"array","items":{"type":"string"},"description":"Meta only."},
                    "cities":{"type":"array","items":{"type":"string"},"description":"Meta only."},
                    "age_min":{"type":"integer","minimum":18,"maximum":65,
                        "description":"18 when left out. Meta and TikTok take an age range; leave it out elsewhere."},
                    "age_max":{"type":"integer","minimum":18,"maximum":65,
                        "description":"65 when left out."},
                    "genders":{"type":"array","items":{"type":"integer","enum":[1,2]},
                        "description":"1 men, 2 women; empty: everybody. Meta and TikTok only."},
                    "interests":{"type":"array","maxItems":25,"description":"Meta only.","items":{"type":"object",
                        "additionalProperties":false,"required":["id","name"],
                        "properties":{"id":{"type":"string"},"name":{"type":"string"}}}},
                    "broad":{"type":"boolean",
                        "description":"Meta only. Let the ad platform find the people itself (Advantage+ audience). Then age_min is 18 to 25 and age_max is 65; for a narrower age range leave it false."},
                    "locales":{"type":"array","items":{"type":"integer"},"description":"Meta only: language ids (Meta's adlocale search)."},
                    "places":{"type":"array","maxItems":200,"description":"Meta only: places with a radius.",
                        "items":{"type":"object","additionalProperties":false,"required":["latitude","longitude","radius_km"],
                            "properties":{"latitude":{"type":"string"},"longitude":{"type":"string"},
                                "radius_km":{"type":"integer","minimum":1,"maximum":80}}}},
                    "zips":{"type":"array","items":{"type":"string"},"description":"Meta only: postal code keys (e.g. US:94304)."},
                    "excluded_regions":{"type":"array","items":{"type":"string"},"description":"Meta only."},
                    "excluded_cities":{"type":"array","items":{"type":"string"},"description":"Meta only."},
                    "behaviors":{"type":"array","description":"Meta only, as interests.","items":{"type":"object",
                        "additionalProperties":false,"required":["id","name"],
                        "properties":{"id":{"type":"string"},"name":{"type":"string"}}}},
                    "excluded_interests":{"type":"array","description":"Meta only.","items":{"type":"object",
                        "additionalProperties":false,"required":["id","name"],
                        "properties":{"id":{"type":"string"},"name":{"type":"string"}}}},
                    "custom_audiences":{"type":"array","items":{"type":"string","pattern":"^[0-9]+$"},
                        "description":"Meta only: the ad account's custom or lookalike audience ids."},
                    "excluded_custom_audiences":{"type":"array","items":{"type":"string","pattern":"^[0-9]+$"},"description":"Meta only."}}},
            "placements":{"description":"automatic when left out. Platforms: Meta (facebook, instagram, messenger, audience_network; with positions and devices), TikTok (tiktok, pangle, global_app_bundle), LinkedIn (linkedin, linkedin_audience_network), Google demand_gen only (youtube_in_stream, youtube_in_feed, youtube_shorts, discover, gmail, display, maps).","oneOf":[{"const":"automatic"},
                {"type":"object","additionalProperties":false,"required":["platforms"],
                 "properties":{"platforms":{"type":"array","minItems":1,
                    "items":{"type":"string","enum":platform::META_PLATFORMS.iter().chain(platform::TIKTOK_PLATFORMS).chain(platform::LINKEDIN_PLATFORMS).chain(platform::GOOGLE_PLATFORMS).collect::<Vec<_>>()}},
                    "positions":{"type":"array","description":"Meta only: narrower places, each of a platform named in platforms; empty: all of them.",
                        "items":{"type":"string","enum":platform::META_POSITIONS.iter().map(|(n, ..)| *n).collect::<Vec<_>>()}},
                    "devices":{"type":"array","items":{"type":"string","enum":["mobile","desktop"]}}}}]},
            "bid":{"type":["object","null"],"additionalProperties":false,"required":["strategy"],
                "description":"Meta and TikTok. lowest_cost when left out.",
                "properties":{"strategy":{"type":"string","enum":["lowest_cost","cost_cap","bid_cap"]},
                    "amount_minor":{"type":["integer","null"],"minimum":1,
                        "description":"The cap in minor units, for cost_cap and bid_cap."}}},
            "schedule":{"type":"array","maxItems":28,
                "description":"Meta and TikTok: the hours of the week the ads run, in the ad account's time zone; all the time when empty. Only with the lowest_cost bid.",
                "items":{"type":"object","additionalProperties":false,"required":["days","start_minute","end_minute"],
                    "properties":{"days":{"type":"array","minItems":1,"items":{"type":"integer","minimum":0,"maximum":6},
                            "description":"0 Sunday to 6 Saturday."},
                        "start_minute":{"type":"integer","minimum":0,"maximum":1380,"multipleOf":60},
                        "end_minute":{"type":"integer","minimum":60,"maximum":1440,"multipleOf":60}}}},
            "frequency":{"type":["object","null"],"additionalProperties":false,
                "required":["max_impressions","every_days"],
                "description":"Reach campaigns on Meta and TikTok (TikTok: every_days 1 to 30): at most max_impressions per person every every_days days.",
                "properties":{"max_impressions":{"type":"integer","minimum":1,"maximum":90},
                    "every_days":{"type":"integer","minimum":1,"maximum":90}}},
            "campaign_type":{"type":["string","null"],"enum":["search","demand_gen","performance_max",null],
                "description":"Google only: search (text ads on Google searches, with keywords), demand_gen (image, video and carousel ads on YouTube, Discover, Gmail, Display and Maps) or performance_max (Google places one set of texts, images and a logo everywhere; conversions only). When left out: search with keywords, demand_gen without. Google's own video and display campaign types cannot be created through its API: demand_gen covers YouTube and Display."},
            "keywords":list_schema(|r| r.keywords,
                "Google search only: the searches the ads answer, 1 to 20, each at most 80 characters and 10 words, none twice. Jeeta sets them as phrase match."),
            "end_at":{"type":"string","format":"date-time",
                "description":"24 hours to 90 days after the campaign's start (Google: 72 hours to 89 days after it really starts); the campaign's own end when a person set one."},
            "ads":{"type":"array","minItems":1,"maxItems":MAX_ADS,"items":ad_schema()},
            "stop_rule":{"type":["object","null"],"additionalProperties":false,
                "required":["max_cost_per_result_minor","after_spend_minor"],
                "description":"When Jeeta stops the campaign by itself because it does badly: once after_spend_minor is spent, a result may cost at most max_cost_per_result_minor, and no result counts as too dear. Only a person lets it go on. Always name one, in minor units of the campaign's currency: what a result may cost the business and still pay, and at least three times that before it is judged.",
                "properties":{"max_cost_per_result_minor":{"type":"integer","minimum":1},
                    "after_spend_minor":{"type":"integer","minimum":1}}},
            "stage":{"type":["string","null"],"enum":["test","scale",null],
                "description":"test: tries something new (keep these to 10 to 20 percent of the ad money); scale: spends on what a test showed to work."},
            "summary":{"type":"string","minLength":1,"maxLength":MAX_TEXT_CHARS},
            "audience_summary":{"type":"string","minLength":1,"maxLength":MAX_TEXT_CHARS}}})
}

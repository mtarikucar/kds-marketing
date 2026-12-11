//! Paused campaign creation and provider reads. One-time writes never retry blindly;
//! ambiguous outcomes must be reconciled by name by the caller.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use jt_app::ports::connectors::*;
use jt_connector::{ConnectorError, Credential};
use serde_json::{Value, json};
use time::Date;
use time::format_description::well_known::Rfc3339;
use time::macros::format_description;

use crate::MetaConnector;
use crate::ads::{account_context, act, ads_token, optional_counter, optional_money};
use crate::credential::{MetaCred, account_of};
use crate::graph::{missing, node, strip_secrets, text};

pub(crate) async fn account_limits(
    c: &MetaConnector,
    cred: &Credential,
    public: &Value,
) -> Result<AdAccountLimits, ConnectorError> {
    let account = act(public)?;
    let app = c.ads_app()?;
    let row = c
        .graph_get(
            &app,
            ads_token(cred)?,
            &[&account],
            &[(
                "fields",
                "account_id,currency,timezone_name,min_daily_budget",
            )],
        )
        .await?;
    let account_id = text(&row["account_id"]).ok_or_else(|| missing("account id"))?;
    if format!("act_{account_id}") != account {
        return Err(ConnectorError::permanent(
            "ad account does not match capability",
        ));
    }
    let currency = text(&row["currency"]).ok_or_else(|| missing("currency"))?;
    Ok(AdAccountLimits {
        minor_unit_exponent: jt_connector::currency_minor_exponent(&currency)
            .ok_or_else(|| ConnectorError::permanent("unsupported ad account currency"))?,
        currency,
        timezone: text(&row["timezone_name"])
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| missing("account timezone"))?,
        min_daily_budget_minor: optional_counter(&row["min_daily_budget"])?
            .ok_or_else(|| missing("minimum daily budget"))?,
        // Meta names a least daily budget only: the least total is that times the days.
        min_total_budget_minor: 0,
    })
}

pub(crate) async fn find_by_name(
    c: &MetaConnector,
    cred: &Credential,
    public: &Value,
    level: AdLevel,
    name: &str,
) -> Result<Option<String>, ConnectorError> {
    let edge = match level {
        AdLevel::Campaign => "campaigns",
        AdLevel::AdSet => "adsets",
        AdLevel::Ad => "ads",
        AdLevel::Creative => "adcreatives",
    };
    let app = c.ads_app()?;
    let token = ads_token(cred)?;
    let filtering = json!([{"field":"name", "operator":"EQUAL", "value":name}]).to_string();
    // Meta refuses a name filter on ad creatives ("(#100) Filtering field 'name' with
    // operation 'equal' is not supported"): read them all and match the name below.
    let mut query = vec![("fields", "id,name")];
    if level != AdLevel::Creative {
        query.push(("filtering", filtering.as_str()));
    }
    let rows = c
        .graph_pages_checked(&app, token, &[&act(public)?, edge], &query)
        .await?;
    let mut ids = Vec::new();
    for row in rows {
        let found_name = row["name"].as_str().ok_or_else(|| missing("object name"))?;
        if found_name == name {
            let id = text(&row["id"]).ok_or_else(|| missing("object id"))?;
            node(&id)?;
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    match ids.len() {
        0 => Ok(None),
        1 => Ok(ids.pop()),
        _ => Err(ConnectorError::permanent(strip_secrets(
            &format!("duplicate Meta objects: {}", ids.join(", ")),
            &[token.to_owned(), app.secret.clone()],
        ))),
    }
}

/// Every created object needs a returned id before its next build step can run.
async fn create(
    c: &MetaConnector,
    cred: &Credential,
    public: &Value,
    edge: &str,
    body: Value,
) -> Result<String, ConnectorError> {
    let app = c.ads_app()?;
    let row = c
        .graph_post_once(&app, ads_token(cred)?, &[&act(public)?, edge], &[], body)
        .await?;
    created_id(&row)
}
fn created_id(row: &Value) -> Result<String, ConnectorError> {
    text(&row["id"])
        .filter(|id| node(id).is_ok())
        .ok_or_else(|| ConnectorError::unknown("Meta creation returned no valid object id"))
}

pub(crate) async fn create_campaign(
    c: &MetaConnector,
    cred: &Credential,
    public: &Value,
    spec: &CampaignSpec,
) -> Result<String, ConnectorError> {
    if spec.lifetime_budget_minor <= 0 {
        return Err(ConnectorError::permanent(
            "campaign lifetime budget must be positive",
        ));
    }
    create(c, cred, public, "campaigns", json!({
        "name":spec.name, "objective":objective(spec.objective),
        "status":"PAUSED", "special_ad_categories":[], "lifetime_budget":spec.lifetime_budget_minor,
        "bid_strategy":match spec.bid_strategy {
            BidStrategy::LowestCost => "LOWEST_COST_WITHOUT_CAP",
            BidStrategy::CostCap => "COST_CAP",
            BidStrategy::BidCap => "LOWEST_COST_WITH_BID_CAP",
        }
    })).await
}

/// Meta's objective (ODAX) for what the campaign is for.
fn objective(o: AdObjective) -> &'static str {
    match o {
        AdObjective::Traffic => "OUTCOME_TRAFFIC",
        AdObjective::Leads => "OUTCOME_LEADS",
        AdObjective::Reach => "OUTCOME_AWARENESS",
        AdObjective::VideoViews | AdObjective::PostEngagement | AdObjective::Messages => {
            "OUTCOME_ENGAGEMENT"
        }
        AdObjective::Sales(_) => "OUTCOME_SALES",
    }
}

/// Meta's `custom_event_type` of a pixel event, and the action type its results are counted as
/// in insights.
fn pixel_event(e: PixelEvent) -> (&'static str, &'static str) {
    match e {
        PixelEvent::Purchase => ("PURCHASE", "offsite_conversion.fb_pixel_purchase"),
        PixelEvent::Lead => ("LEAD", "offsite_conversion.fb_pixel_lead"),
        PixelEvent::CompleteRegistration => (
            "COMPLETE_REGISTRATION",
            "offsite_conversion.fb_pixel_complete_registration",
        ),
        PixelEvent::AddToCart => ("ADD_TO_CART", "offsite_conversion.fb_pixel_add_to_cart"),
        PixelEvent::InitiatedCheckout => (
            "INITIATED_CHECKOUT",
            "offsite_conversion.fb_pixel_initiate_checkout",
        ),
        PixelEvent::AddPaymentInfo => (
            "ADD_PAYMENT_INFO",
            "offsite_conversion.fb_pixel_add_payment_info",
        ),
        PixelEvent::AddToWishlist => (
            "ADD_TO_WISHLIST",
            "offsite_conversion.fb_pixel_add_to_wishlist",
        ),
        PixelEvent::ContentView => ("CONTENT_VIEW", "offsite_conversion.fb_pixel_view_content"),
        PixelEvent::Search => ("SEARCH", "offsite_conversion.fb_pixel_search"),
    }
}

/// The ad set's `destination_type` for conversations in `apps`.
fn messaging_destination(apps: &[String]) -> Result<&'static str, ConnectorError> {
    let has = |a: &str| apps.iter().any(|x| x == a);
    Ok(
        match (has("messenger"), has("instagram"), has("whatsapp")) {
            (true, false, false) => "MESSENGER",
            (false, true, false) => "INSTAGRAM_DIRECT",
            (false, false, true) => "WHATSAPP",
            (true, false, true) => "MESSAGING_MESSENGER_WHATSAPP",
            (true, true, false) => "MESSAGING_INSTAGRAM_DIRECT_MESSENGER",
            (false, true, true) => "MESSAGING_INSTAGRAM_DIRECT_WHATSAPP",
            (true, true, true) => "MESSAGING_INSTAGRAM_DIRECT_MESSENGER_WHATSAPP",
            (false, false, false) => {
                return Err(ConnectorError::permanent(
                    "a messages campaign names its apps",
                ));
            }
        },
    )
}

pub(crate) async fn create_adset(
    c: &MetaConnector,
    cred: &Credential,
    public: &Value,
    spec: &AdSetSpec,
) -> Result<String, ConnectorError> {
    node(&spec.campaign_id)?;
    if spec.end_at <= spec.start_at {
        return Err(ConnectorError::permanent("ad set end must follow start"));
    }
    let audience = &spec.audience;
    let mut geo = json!({});
    if !audience.countries.is_empty() {
        geo["countries"] = json!(audience.countries);
    }
    if !audience.regions.is_empty() {
        geo["regions"] = json!(
            audience
                .regions
                .iter()
                .map(|key| json!({"key":key}))
                .collect::<Vec<_>>()
        );
    }
    if !audience.cities.is_empty() {
        geo["cities"] = json!(
            audience
                .cities
                .iter()
                .map(|key| json!({"key":key}))
                .collect::<Vec<_>>()
        );
    }
    let more = &audience.more;
    if !more.places.is_empty() {
        geo["custom_locations"] = json!(
            more.places
                .iter()
                .map(|p| json!({
                    "latitude": f64::from(p.latitude_e6) / 1_000_000.0,
                    "longitude": f64::from(p.longitude_e6) / 1_000_000.0,
                    "radius": p.radius_km,
                    "distance_unit": "kilometer"
                }))
                .collect::<Vec<_>>()
        );
    }
    if !more.zips.is_empty() {
        geo["zips"] = json!(
            more.zips
                .iter()
                .map(|key| json!({"key":key}))
                .collect::<Vec<_>>()
        );
    }
    let keys = |list: &[String]| {
        list.iter()
            .map(|key| json!({"key":key}))
            .collect::<Vec<_>>()
    };
    let ids = |list: &[String]| list.iter().map(|id| json!({"id":id})).collect::<Vec<_>>();
    let mut targeting = json!({"geo_locations":geo,"age_min":audience.age_min,"targeting_automation":{"advantage_audience":u8::from(audience.broad)}});
    if !more.excluded_regions.is_empty() || !more.excluded_cities.is_empty() {
        let mut excluded = json!({});
        if !more.excluded_regions.is_empty() {
            excluded["regions"] = json!(keys(&more.excluded_regions));
        }
        if !more.excluded_cities.is_empty() {
            excluded["cities"] = json!(keys(&more.excluded_cities));
        }
        targeting["excluded_geo_locations"] = excluded;
    }
    if !more.locales.is_empty() {
        targeting["locales"] = json!(more.locales);
    }
    if !more.custom_audiences.is_empty() {
        targeting["custom_audiences"] = json!(ids(&more.custom_audiences));
    }
    if !more.excluded_custom_audiences.is_empty() {
        targeting["excluded_custom_audiences"] = json!(ids(&more.excluded_custom_audiences));
    }
    if !more.excluded_interests.is_empty() {
        targeting["exclusions"] = json!({"interests": more.excluded_interests});
    }
    // With Advantage+ audience on, Meta fixes the upper age at 65 and takes no `age_max` (and a
    // lower age of 18 to 25 only): <https://developers.facebook.com/docs/marketing-api/audiences/reference/targeting-expansion/advantage-audience/>.
    if audience.broad {
        if audience.age_min > 25 || audience.age_max != 65 {
            return Err(ConnectorError::permanent(
                "a broad audience takes a lower age of 18 to 25 and no upper age below 65",
            ));
        }
    } else {
        targeting["age_max"] = json!(audience.age_max);
    }
    let male = audience.genders.contains(&AdGender::Male);
    let female = audience.genders.contains(&AdGender::Female);
    if male != female {
        targeting["genders"] = json!([if male { 1 } else { 2 }]);
    }
    if !audience.interests.is_empty() || !more.behaviors.is_empty() {
        let mut flexible = json!({});
        if !audience.interests.is_empty() {
            flexible["interests"] = json!(audience.interests);
        }
        if !more.behaviors.is_empty() {
            flexible["behaviors"] = json!(more.behaviors);
        }
        targeting["flexible_spec"] = json!([flexible]);
    }
    if let AdPlacements::Platforms(platforms) = &spec.placements {
        targeting["publisher_platforms"] = json!(
            platforms
                .iter()
                .map(|p| platform_name(*p))
                .collect::<Vec<_>>()
        );
        let options = &spec.options;
        for platform in platforms {
            let positions: Vec<&str> = options
                .positions
                .iter()
                .filter(|p| p.platform == *platform)
                .map(|p| p.position.as_str())
                .collect();
            if !positions.is_empty() {
                targeting[format!("{}_positions", platform_name(*platform))] = json!(positions);
            }
        }
    }
    if !spec.options.devices.is_empty() {
        targeting["device_platforms"] = json!(spec.options.devices);
    }
    let mut body = json!({"name":spec.name,"campaign_id":spec.campaign_id,"status":"PAUSED","billing_event":"IMPRESSIONS","targeting":targeting,
        "start_time":spec.start_at.format(&Rfc3339).map_err(|_| ConnectorError::permanent("invalid ad set start time"))?,
        "end_time":spec.end_at.format(&Rfc3339).map_err(|_| ConnectorError::permanent("invalid ad set end time"))?});
    match &spec.goal {
        AdSetGoal::LinkClicks => body["optimization_goal"] = json!("LINK_CLICKS"),
        AdSetGoal::Leads { page_id } => {
            node(page_id)?;
            body["optimization_goal"] = json!("LEAD_GENERATION");
            body["destination_type"] = json!("ON_AD");
            body["promoted_object"] = json!({"page_id":page_id});
        }
        AdSetGoal::Reach => body["optimization_goal"] = json!("REACH"),
        AdSetGoal::ThruPlay => {
            body["optimization_goal"] = json!("THRUPLAY");
            body["destination_type"] = json!("ON_VIDEO");
        }
        AdSetGoal::PostEngagement => {
            body["optimization_goal"] = json!("POST_ENGAGEMENT");
            body["destination_type"] = json!("ON_POST");
        }
        AdSetGoal::Conversations { page_id, apps } => {
            node(page_id)?;
            body["optimization_goal"] = json!("CONVERSATIONS");
            body["destination_type"] = json!(messaging_destination(apps)?);
            body["promoted_object"] = json!({"page_id":page_id});
        }
        AdSetGoal::Conversions { pixel_id, event } => {
            node(pixel_id)?;
            body["optimization_goal"] = json!("OFFSITE_CONVERSIONS");
            body["destination_type"] = json!("WEBSITE");
            body["promoted_object"] =
                json!({"pixel_id":pixel_id,"custom_event_type":pixel_event(*event).0});
        }
    }
    let options = &spec.options;
    if let Some(amount) = options.bid_amount_minor {
        body["bid_amount"] = json!(amount);
    }
    if !options.schedule.is_empty() {
        // Hours of the week need a lifetime budget, which the campaign carries (B32).
        body["pacing_type"] = json!(["day_parting"]);
        body["adset_schedule"] = json!(
            options
                .schedule
                .iter()
                .map(|h| json!({"days":h.days,"start_minute":h.start_minute,"end_minute":h.end_minute}))
                .collect::<Vec<_>>()
        );
    }
    if let (Some((max, days)), AdSetGoal::Reach) = (options.frequency, &spec.goal) {
        body["frequency_control_specs"] =
            json!([{"event":"IMPRESSIONS","interval_days":days,"max_frequency":max}]);
    }
    create(c, cred, public, "adsets", body).await
}

fn platform_name(p: AdPlatform) -> &'static str {
    match p {
        AdPlatform::Facebook => "facebook",
        AdPlatform::Instagram => "instagram",
        AdPlatform::Messenger => "messenger",
        AdPlatform::AudienceNetwork => "audience_network",
        AdPlatform::Threads => "threads",
        // Another platform's apps are never a Meta ad set's.
        AdPlatform::Tiktok
        | AdPlatform::Pangle
        | AdPlatform::GlobalAppBundle
        | AdPlatform::Linkedin
        | AdPlatform::LinkedinAudienceNetwork
        | AdPlatform::YoutubeInStream
        | AdPlatform::YoutubeInFeed
        | AdPlatform::YoutubeShorts
        | AdPlatform::Discover
        | AdPlatform::Gmail
        | AdPlatform::Display
        | AdPlatform::Maps => "facebook",
    }
}

/// Uploads a video Meta fetches from `url` itself (`POST /act_{id}/advideos {file_url}`): its
/// id. Meta then processes it; a creative waits until it is ready ([`video_ready`]).
pub(crate) async fn upload_video(
    c: &MetaConnector,
    cred: &Credential,
    public: &Value,
    url: &url::Url,
    name: &str,
) -> Result<String, ConnectorError> {
    if url.scheme() != "https" {
        return Err(ConnectorError::permanent(
            "an ad video is fetched over https",
        ));
    }
    let app = c.ads_app()?;
    let row = c
        .graph_post_once(
            &app,
            ads_token(cred)?,
            &[&act(public)?, "advideos"],
            &[],
            json!({"name":name,"file_url":url.as_str()}),
        )
        .await?;
    created_id(&row)
}

/// The title under which an Instagram post's video is kept among the ad account's videos.
fn instagram_video_title(media: &str) -> String {
    format!("jeeta-ig-{media}")
}

/// An Instagram video post (a Reel) as a video of the ad account: its video id, its cover and
/// the post's caption; `None` for a post that is not a video, or that Meta does not show to the
/// ad account's token (then the post itself is run as before). The video is copied once: a copy
/// made before is found by its title. A copy Meta is still processing is `Transient`.
async fn instagram_video(
    c: &MetaConnector,
    cred: &Credential,
    public: &Value,
    media: &str,
) -> Result<Option<(String, Option<String>, String)>, ConnectorError> {
    let app = c.ads_app()?;
    let token = ads_token(cred)?;
    let Ok(post) = c
        .graph_get(
            &app,
            token,
            &[node(media)?],
            &[("fields", "media_type,media_url,caption")],
        )
        .await
    else {
        return Ok(None);
    };
    if post["media_type"].as_str() != Some("VIDEO") {
        return Ok(None);
    }
    let caption = text(&post["caption"]).unwrap_or_default();
    let title = instagram_video_title(media);
    let videos = c
        .graph_get(
            &app,
            token,
            &[&act(public)?, "advideos"],
            &[("fields", "id,title"), ("limit", "500")],
        )
        .await?;
    let found = videos["data"].as_array().and_then(|rows| {
        rows.iter()
            .find(|r| r["title"].as_str() == Some(title.as_str()))
            .and_then(|r| text(&r["id"]))
    });
    let video = match found {
        Some(id) => id,
        None => {
            let url = text(&post["media_url"])
                .and_then(|u| url::Url::parse(&u).ok())
                .ok_or_else(|| {
                    ConnectorError::permanent("Meta gives no address for the Instagram video")
                })?;
            if url.scheme() != "https" {
                return Err(ConnectorError::permanent(
                    "an ad video is fetched over https",
                ));
            }
            let row = c
                .graph_post_once(
                    &app,
                    token,
                    &[&act(public)?, "advideos"],
                    &[],
                    json!({"name":title,"title":title,"file_url":url.as_str()}),
                )
                .await?;
            created_id(&row)?
        }
    };
    let cover = video_ready(c, cred, &video).await?;
    Ok(Some((video, cover, caption)))
}

/// A video's cover: what Meta made of it when no cover image was given (its preferred
/// thumbnail). A video that Meta is still processing is `Transient` (the build asks again
/// later); one it could not process is `Permanent`.
async fn video_ready(
    c: &MetaConnector,
    cred: &Credential,
    video: &str,
) -> Result<Option<String>, ConnectorError> {
    let app = c.ads_app()?;
    let token = ads_token(cred)?;
    let row = c
        .graph_get(
            &app,
            token,
            &[node(video)?],
            &[("fields", "status,picture")],
        )
        .await?;
    match row["status"]["video_status"].as_str() {
        Some("ready") => {}
        Some("error") => {
            return Err(ConnectorError::permanent(
                "Meta could not process the ad's video",
            ));
        }
        _ => {
            return Err(ConnectorError::transient(
                "Meta is still processing the ad's video",
            ));
        }
    }
    let thumbs = c
        .graph_get(
            &app,
            token,
            &[node(video)?, "thumbnails"],
            &[("fields", "uri,is_preferred")],
        )
        .await
        .ok();
    let preferred = thumbs.as_ref().and_then(|t| {
        let rows = t["data"].as_array()?;
        rows.iter()
            .find(|r| r["is_preferred"].as_bool() == Some(true))
            .or_else(|| rows.first())
            .and_then(|r| text(&r["uri"]))
    });
    Ok(preferred.or_else(|| text(&row["picture"])))
}

pub(crate) async fn upload_image(
    c: &MetaConnector,
    cred: &Credential,
    public: &Value,
    bytes: &[u8],
    name: &str,
) -> Result<String, ConnectorError> {
    if bytes.is_empty() {
        return Err(ConnectorError::permanent("ad image is empty"));
    }
    let app = c.ads_app()?;
    let row = c
        .graph_post_once(
            &app,
            ads_token(cred)?,
            &[&act(public)?, "adimages"],
            &[],
            json!({"name":name,"bytes":STANDARD.encode(bytes)}),
        )
        .await?;
    let images = row["images"]
        .as_object()
        .filter(|images| images.len() == 1)
        .ok_or_else(|| ConnectorError::unknown("image upload returned no unique image"))?;
    images
        .values()
        .next()
        .and_then(|image| text(&image["hash"]))
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ConnectorError::unknown("image upload returned no hash"))
}

pub(crate) async fn create_lead_form(
    c: &MetaConnector,
    cred: &Credential,
    public: &Value,
    spec: &LeadFormSpec,
) -> Result<String, ConnectorError> {
    let MetaCred::Page { page_id, token } = MetaCred::of(cred, "create lead form")? else {
        return Err(ConnectorError::permanent(
            "lead forms require a Page credential",
        ));
    };
    if account_of(public) != Some(page_id) {
        return Err(ConnectorError::permanent(
            "lead form page does not match credential",
        ));
    }
    let app = c.ads_app()?;
    let row=c.graph_post_once(&app,token,&[node(page_id)?,"leadgen_forms"],&[],json!({"name":spec.name,
        "questions":spec.questions.iter().map(|q| json!({"type":match q {LeadQuestion::FullName=>"FULL_NAME",LeadQuestion::Email=>"EMAIL",LeadQuestion::Phone=>"PHONE_NUMBER"}})).collect::<Vec<_>>(),
        "privacy_policy":{"url":spec.privacy_policy_url},"follow_up_action_url":spec.thank_you_url,"locale":spec.locale})).await?;
    created_id(&row)
}

fn cta_type(call_to_action: CallToAction) -> &'static str {
    match call_to_action {
        CallToAction::LearnMore => "LEARN_MORE",
        CallToAction::SignUp => "SIGN_UP",
        CallToAction::ShopNow => "SHOP_NOW",
        CallToAction::ContactUs => "CONTACT_US",
        CallToAction::GetQuote => "GET_QUOTE",
        CallToAction::Subscribe => "SUBSCRIBE",
        CallToAction::ApplyNow => "APPLY_NOW",
        CallToAction::BookNow => "BOOK_NOW",
        CallToAction::Download => "DOWNLOAD",
        CallToAction::OrderNow => "ORDER_NOW",
        CallToAction::BuyNow => "BUY_NOW",
        CallToAction::GetOffer => "GET_OFFER",
        CallToAction::WatchMore => "WATCH_MORE",
        CallToAction::SeeMenu => "SEE_MENU",
        CallToAction::CallNow => "CALL_NOW",
        CallToAction::GetDirections => "GET_DIRECTIONS",
        CallToAction::DonateNow => "DONATE_NOW",
        CallToAction::ListenNow => "LISTEN_NOW",
        CallToAction::RequestTime => "REQUEST_TIME",
        CallToAction::InquireNow => "INQUIRE_NOW",
        CallToAction::BookTravel => "BOOK_TRAVEL",
        CallToAction::SendWhatsappMessage => "WHATSAPP_MESSAGE",
        CallToAction::NoButton => "NO_BUTTON",
    }
}

/// A conversation's button in `app`, and the link Meta's examples give it
/// (<https://developers.facebook.com/docs/marketing-api/ad-creative/messaging-ads/click-to-multidestination>,
/// read 2026-12-11): Instagram Direct takes no link.
fn message_button(app: &str) -> (&'static str, &'static str, Option<&'static str>) {
    match app {
        "instagram" => ("INSTAGRAM_MESSAGE", "INSTAGRAM_DIRECT", None),
        "whatsapp" => (
            "WHATSAPP_MESSAGE",
            "WHATSAPP",
            Some("https://api.whatsapp.com/send"),
        ),
        _ => (
            "MESSAGE_PAGE",
            "MESSENGER",
            Some("https://fb.com/messenger_doc/"),
        ),
    }
}

/// The ad's button and the link it leads to (`None` for an ad with no link), from its action.
fn button(spec: &CreativeSpec) -> Result<(Option<Value>, Option<String>), ConnectorError> {
    let cta = spec.call_to_action.map(cta_type);
    Ok(match &spec.action {
        CreativeAction::Link { url } => (
            cta.map(|t| json!({"type":t,"value":{"link":url}})),
            Some(url.to_string()),
        ),
        CreativeAction::LeadForm { form_id, url } => {
            node(form_id)?;
            let t = cta.ok_or_else(|| {
                ConnectorError::permanent("a lead form ad needs its call to action")
            })?;
            (
                Some(json!({"type":t,"value":{"lead_gen_form_id":form_id}})),
                Some(url.to_string()),
            )
        }
        CreativeAction::Message { apps } => {
            let first = apps
                .first()
                .ok_or_else(|| ConnectorError::permanent("a messages ad names its apps"))?;
            let (t, destination, link) = message_button(first);
            (
                Some(json!({"type":t,"value":{"app_destination":destination}})),
                link.map(str::to_owned),
            )
        }
        CreativeAction::None => (None, None),
    })
}

/// Everything of a creative but its name: what the ad shows, in the shape its format takes
/// (<https://developers.facebook.com/docs/marketing-api/reference/ad-creative-object-story-spec/>,
/// <https://developers.facebook.com/docs/instagram/ads-api/guides/use-posts-as-ads/>). A video
/// still being processed by Meta is `Transient`: the build asks again later.
async fn creative_body(
    c: &MetaConnector,
    cred: &Credential,
    spec: &CreativeSpec,
    // The ad account, when the creative is being made (not for a preview): an Instagram video
    // post is then copied to the account's videos (see [`instagram_video`]).
    account: Option<&Value>,
) -> Result<Value, ConnectorError> {
    let page_id = spec
        .identity_id
        .as_deref()
        .ok_or_else(|| ConnectorError::permanent("a Meta ad needs its page"))?;
    node(page_id)?;
    if let Some(id) = &spec.instagram_user_id {
        node(id)?;
    }
    let (cta, link) = button(spec)?;
    let mut body = match &spec.format {
        CreativeFormat::ExistingPost {
            instagram_media_id,
            page_post_id,
            ..
        } => {
            let mut body = match (instagram_media_id, page_post_id) {
                (Some(media), _) => {
                    node(media)?;
                    let ig = spec.instagram_user_id.as_deref().ok_or_else(|| {
                        ConnectorError::permanent("an Instagram post's ad needs its account")
                    })?;
                    let copied = match account {
                        Some(public) => instagram_video(c, cred, public, media).await?,
                        None => None,
                    };
                    if let Some((video, cover, caption)) = copied {
                        // Meta runs an Instagram-only video post only once it is on Facebook
                        // too (#100/1815279): its video, copied to the ad account, runs as a
                        // video ad of the same account with the post's caption.
                        let mut data = json!({"video_id":video,"message":caption});
                        if let Some(cover) = cover {
                            data["image_url"] = json!(cover);
                        }
                        if let Some(cta) = cta {
                            data["call_to_action"] = cta;
                        }
                        return Ok(json!({"object_story_spec":{"page_id":page_id,
                            "instagram_user_id":ig,"video_data":data}}));
                    }
                    json!({"object_id":page_id,"instagram_user_id":ig,
                        "source_instagram_media_id":media})
                }
                (None, Some(post)) => {
                    if post.is_empty() || !post.chars().all(|c| c.is_ascii_digit() || c == '_') {
                        return Err(ConnectorError::permanent("invalid Page post id"));
                    }
                    let mut body = json!({"object_story_id":post});
                    if let Some(ig) = &spec.instagram_user_id {
                        body["instagram_user_id"] = json!(ig);
                    }
                    body
                }
                (None, None) => {
                    return Err(ConnectorError::permanent(
                        "an existing post ad names its post",
                    ));
                }
            };
            if let Some(cta) = cta {
                body["call_to_action"] = cta;
            }
            body
        }
        format => {
            let mut story = json!({"page_id":page_id});
            if let Some(id) = &spec.instagram_user_id {
                story["instagram_user_id"] = json!(id);
            }
            match format {
                CreativeFormat::Image => {
                    let image_hash = spec
                        .image
                        .as_deref()
                        .ok_or_else(|| ConnectorError::permanent("a Meta ad needs its image"))?;
                    if matches!(spec.action, CreativeAction::None) {
                        // No link: a photo post of the Page.
                        story["photo_data"] =
                            json!({"image_hash":image_hash,"caption":spec.primary_text});
                    } else {
                        let mut data = json!({"message":spec.primary_text,"image_hash":image_hash});
                        if !spec.headline.is_empty() {
                            data["name"] = json!(spec.headline);
                        }
                        if let Some(link) = &link {
                            data["link"] = json!(link);
                        }
                        if let Some(description) = &spec.description {
                            data["description"] = json!(description);
                        }
                        if let Some(cta) = cta {
                            data["call_to_action"] = cta;
                        }
                        story["link_data"] = data;
                    }
                }
                CreativeFormat::Video { video, thumbnail } => {
                    let made = video_ready(c, cred, video).await?;
                    let mut data = json!({"video_id":video,"message":spec.primary_text});
                    match (thumbnail, made) {
                        (Some(hash), _) => data["image_hash"] = json!(hash),
                        (None, Some(url)) => data["image_url"] = json!(url),
                        (None, None) => {
                            return Err(ConnectorError::transient(
                                "Meta has no cover for the ad's video yet",
                            ));
                        }
                    }
                    if !spec.headline.is_empty() {
                        data["title"] = json!(spec.headline);
                    }
                    if let Some(description) = &spec.description {
                        data["link_description"] = json!(description);
                    }
                    if let Some(mut cta) = cta {
                        if let (Some(link), CreativeAction::Message { .. }) = (&link, &spec.action)
                        {
                            cta["value"]["link"] = json!(link);
                        }
                        data["call_to_action"] = cta;
                    }
                    story["video_data"] = data;
                }
                CreativeFormat::Carousel { cards } => {
                    let link = link.ok_or_else(|| {
                        ConnectorError::permanent("a carousel leads to a website")
                    })?;
                    let mut children = Vec::new();
                    for card in cards {
                        let url = card
                            .url
                            .as_ref()
                            .map(|u| u.to_string())
                            .unwrap_or(link.clone());
                        let mut child = json!({"link":url,"name":card.headline});
                        if let Some(d) = &card.description {
                            child["description"] = json!(d);
                        }
                        match (&card.image, &card.video) {
                            (_, Some(video)) => {
                                child["video_id"] = json!(video);
                                match video_ready(c, cred, video).await? {
                                    Some(picture) => child["picture"] = json!(picture),
                                    None => {
                                        return Err(ConnectorError::transient(
                                            "Meta has no cover for a card's video yet",
                                        ));
                                    }
                                }
                            }
                            (Some(hash), None) => child["image_hash"] = json!(hash),
                            (None, None) => {
                                return Err(ConnectorError::permanent("a card has no medium"));
                            }
                        }
                        if let Some(t) = spec.call_to_action.map(cta_type) {
                            child["call_to_action"] = json!({"type":t,"value":{"link":url}});
                        }
                        children.push(child);
                    }
                    let mut data = json!({"link":link,"message":spec.primary_text,
                        "child_attachments":children,"multi_share_optimized":true,
                        "multi_share_end_card":false});
                    if let Some(cta) = cta {
                        data["call_to_action"] = cta;
                    }
                    story["link_data"] = data;
                }
                CreativeFormat::ExistingPost { .. } => unreachable!("matched above"),
            }
            json!({"object_story_spec":story})
        }
    };
    // Conversations in more than one app: Meta picks the app per person.
    if let CreativeAction::Message { apps } = &spec.action
        && apps.len() > 1
    {
        body["asset_feed_spec"] = json!({"optimization_type":"DOF_MESSAGING_DESTINATION",
            "call_to_actions": apps.iter().map(|app| {
                let (t, destination, link) = message_button(app);
                json!({"type":t,"value":{"app_destination":destination,
                    "link": link.unwrap_or("https://www.instagram.com")}})
            }).collect::<Vec<_>>()});
    }
    Ok(body)
}

pub(crate) async fn create_creative(
    c: &MetaConnector,
    cred: &Credential,
    public: &Value,
    spec: &CreativeSpec,
) -> Result<String, ConnectorError> {
    // The ad that runs is the one that was planned and checked: Meta's Product showcase, which
    // from v27.0 Meta may turn on by itself for a creative that says nothing about it (products
    // of the account's catalog shown with the ad), is declined (design 2026-11-10 B55).
    let mut body = creative_body(c, cred, spec, Some(public)).await?;
    body["name"] = json!(spec.name);
    body["degrees_of_freedom_spec"] = json!({"creative_features_spec":{"product_extensions":{
        "enroll_status":"OPT_OUT","action_metadata":{"type":"MANUAL"}}}});
    create(c, cred, public, "adcreatives", body).await
}
pub(crate) async fn create_ad(
    c: &MetaConnector,
    cred: &Credential,
    public: &Value,
    spec: &AdSpec,
) -> Result<String, ConnectorError> {
    node(&spec.adset_id)?;
    node(&spec.creative_id)?;
    create(c,cred,public,"ads",json!({"name":spec.name,"adset_id":spec.adset_id,"creative":{"creative_id":spec.creative_id},"status":"PAUSED"})).await
}

fn provider_status(value: &Value) -> Result<ProviderAdStatus, ConnectorError> {
    let status = value.as_str().ok_or_else(|| missing("effective status"))?;
    Ok(match status {
        "ACTIVE" => ProviderAdStatus::Active,
        "PAUSED" | "CAMPAIGN_PAUSED" | "ADSET_PAUSED" => ProviderAdStatus::Paused,
        "PENDING_REVIEW" | "IN_PROCESS" | "PREAPPROVED" => ProviderAdStatus::InReview,
        "DISAPPROVED" => ProviderAdStatus::Disapproved,
        "WITH_ISSUES" => ProviderAdStatus::WithIssues,
        "ARCHIVED" | "DELETED" => ProviderAdStatus::Archived,
        other => ProviderAdStatus::Other(other.to_owned()),
    })
}
fn feedback(value: &Value, reasons: &mut Vec<String>) {
    match value {
        Value::String(s) if !s.trim().is_empty() => reasons.push(s.clone()),
        Value::Array(values) => {
            for v in values {
                feedback(v, reasons);
            }
        }
        Value::Object(values) => {
            for v in values.values() {
                feedback(v, reasons);
            }
        }
        _ => {}
    }
}

fn check_campaign_account(row: &Value, account: &str) -> Result<(), ConnectorError> {
    let account_id = text(&row["account_id"]).ok_or_else(|| missing("campaign account id"))?;
    if format!("act_{account_id}") != account {
        return Err(ConnectorError::permanent(
            "campaign belongs to another account",
        ));
    }
    Ok(())
}

pub(crate) async fn campaign_state(
    c: &MetaConnector,
    cred: &Credential,
    public: &Value,
    campaign_id: &str,
) -> Result<CampaignProviderState, ConnectorError> {
    let account = act(public)?;
    let app = c.ads_app()?;
    let token = ads_token(cred)?;
    let row = c
        .graph_get(
            &app,
            token,
            &[node(campaign_id)?],
            &[("fields", "account_id,effective_status")],
        )
        .await?;
    check_campaign_account(&row, &account)?;
    let campaign = provider_status(&row["effective_status"])?;
    let rows = c
        .graph_pages_checked(
            &app,
            token,
            &[node(campaign_id)?, "ads"],
            &[("fields", "id,name,effective_status,ad_review_feedback")],
        )
        .await?;
    let ads = rows
        .iter()
        .map(|row| {
            let mut reasons = Vec::new();
            feedback(&row["ad_review_feedback"], &mut reasons);
            Ok(ProviderAd {
                ad_id: text(&row["id"]).ok_or_else(|| missing("ad id"))?,
                name: text(&row["name"]).ok_or_else(|| missing("ad name"))?,
                status: provider_status(&row["effective_status"])?,
                feedback: (!reasons.is_empty()).then(|| {
                    strip_secrets(&reasons.join("; "), &[token.to_owned(), app.secret.clone()])
                }),
            })
        })
        .collect::<Result<_, ConnectorError>>()?;
    Ok(CampaignProviderState { campaign, ads })
}

pub(crate) async fn ad_days(
    c: &MetaConnector,
    cred: &Credential,
    public: &Value,
    campaign_id: &str,
    objective: AdObjective,
    since: Date,
    until: Date,
) -> Result<Vec<AdDay>, ConnectorError> {
    node(campaign_id)?;
    // What the campaign is for, and nothing else: a traffic campaign's page may also record
    // leads, which are not this campaign's result.
    let result_kind = match objective {
        AdObjective::Leads => "lead",
        AdObjective::Traffic => "link_click",
        // Reach is a field of its own, not an action.
        AdObjective::Reach => "",
        AdObjective::VideoViews => "video_thruplay_watched",
        AdObjective::PostEngagement => "post_engagement",
        AdObjective::Messages => "onsite_conversion.messaging_conversation_started_7d",
        AdObjective::Sales(event) => pixel_event(event).1,
    };
    if since > until {
        return Err(ConnectorError::permanent("insight date range is reversed"));
    }
    let context = account_context(c, cred, public).await?;
    let app = c.ads_app()?;
    let campaign = c
        .graph_get(
            &app,
            ads_token(cred)?,
            &[campaign_id],
            &[("fields", "account_id")],
        )
        .await?;
    check_campaign_account(&campaign, &format!("act_{}", context.account_id))?;
    let range = json!({"since":since.to_string(),"until":until.to_string()}).to_string();
    let rows = c
        .graph_pages_checked(
            &app,
            ads_token(cred)?,
            &[campaign_id, "insights"],
            &[
                ("level", "ad"),
                ("time_increment", "1"),
                ("time_range", &range),
                (
                    "fields",
                    "ad_id,date_start,spend,impressions,clicks,reach,actions,video_thruplay_watched_actions",
                ),
            ],
        )
        .await?;
    rows.iter()
        .map(|row| {
            let day = row["date_start"]
                .as_str()
                .and_then(|s| Date::parse(s, &format_description!("[year]-[month]-[day]")).ok())
                .ok_or_else(|| missing("result date"))?;
            if day < since || day > until {
                return Err(ConnectorError::permanent(
                    "insight date outside requested range",
                ));
            }
            let results = match objective {
                AdObjective::Reach => optional_counter(&row["reach"])?,
                AdObjective::VideoViews => match row["video_thruplay_watched_actions"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|a| a["action_type"] == "video_view")
                {
                    Some(action) => optional_counter(&action["value"])?,
                    None => None,
                },
                _ => match row["actions"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|a| a["action_type"] == result_kind)
                {
                    Some(action) => optional_counter(&action["value"])?,
                    None => None,
                },
            };
            Ok(AdDay {
                ad_id: text(&row["ad_id"]).ok_or_else(|| missing("ad id"))?,
                day,
                spend_minor: optional_money(&row["spend"], context.minor_unit_exponent)?,
                impressions: optional_counter(&row["impressions"])?,
                clicks: optional_counter(&row["clicks"])?,
                results,
            })
        })
        .collect()
}

pub(crate) async fn preview(
    c: &MetaConnector,
    cred: &Credential,
    public: &Value,
    creative: &CreativeSpec,
    placement: AdPlacement,
) -> Result<String, ConnectorError> {
    let app = c.ads_app()?;
    let format = match placement {
        AdPlacement::FacebookFeed => "MOBILE_FEED_STANDARD",
        AdPlacement::InstagramFeed => "INSTAGRAM_STANDARD",
        AdPlacement::InstagramStory => "INSTAGRAM_STORY",
        AdPlacement::InstagramReels => "INSTAGRAM_REELS",
        AdPlacement::FacebookStory => "FACEBOOK_STORY_MOBILE",
        AdPlacement::FacebookReels => "FACEBOOK_REELS_MOBILE",
        AdPlacement::InstagramExplore => "INSTAGRAM_EXPLORE_CONTEXTUAL",
        AdPlacement::FacebookMarketplace => "MARKETPLACE_MOBILE",
        AdPlacement::MessengerInbox => "MESSENGER_MOBILE_INBOX_MEDIA",
        AdPlacement::AudienceNetwork => "MOBILE_INTERSTITIAL",
    };
    let creative = creative_body(c, cred, creative, None).await?.to_string();
    let row = c
        .graph_get(
            &app,
            ads_token(cred)?,
            &[&act(public)?, "generatepreviews"],
            &[("creative", &creative), ("ad_format", format)],
        )
        .await?;
    row["data"]
        .as_array()
        .and_then(|rows| rows.first())
        .and_then(|row| row["body"].as_str())
        .map(str::to_owned)
        .ok_or_else(|| missing("preview body"))
}

//! What an ad account knows beyond one campaign's daily numbers:
//!
//! - a campaign's numbers cut one way ([`breakdown`]): `GET /{campaign}/insights?breakdowns=…`;
//! - the account's saved audiences ([`audiences`]: `GET /act_{id}/customaudiences`) and making
//!   one ([`create_audience`]: `POST /act_{id}/customaudiences`): the viewers of videos
//!   (`subtype=ENGAGEMENT`, a rule a video) or the people most like another audience
//!   (`subtype=LOOKALIKE`), both made of what Meta knows of its own users; or a customer list
//!   (`subtype=CUSTOM`), made empty and sent its members as SHA-256 hashes ([`fill_audience`]:
//!   `POST /{audience}/users`, or `/usersreplace` to send the whole list in place of the old);
//! - where the account never shows its ads ([`placement_controls`], [`set_placement_controls`]:
//!   `/act_{id}/account_controls`), which stands whatever an ad set asks;
//! - where Meta says an ad set is shown ([`applied_placements`]: `GET /{adset}?fields=targeting`),
//!   so a plan's named placements can be compared with what Meta kept of them.

use std::collections::{BTreeMap, BTreeSet};

use jt_app::ports::connectors::{
    AdBreakdown, AdBreakdownRow, AdObjective, AdReach, AppliedPlacements, AudienceFill,
    AudienceSpec, HashedContact, PlacementControls, SavedAudience, SiteEvent, SiteSignal,
    VideoWatched,
};
use jt_connector::{ConnectorError, Credential};
use serde_json::{Value, json};
use time::{Date, OffsetDateTime};

use crate::MetaConnector;
use crate::ads::{account_context, act, ads_token, optional_counter, optional_money};
use crate::campaigns::{INSIGHT_FIELDS, check_campaign_account, results_of};
use crate::graph::{integer, missing, node, text};

/// The places Meta lets an account rule out for every campaign.
pub(crate) const PLACEMENT_OPTIONS: &[&str] = &[
    "audience_network_classic",
    "audience_network_rewarded_video",
    "audience_network_instream_video",
    "facebook_marketplace",
    "facebook_right_hand_column",
];

/// The fields a saved audience is read with.
const AUDIENCE_FIELDS: &str = "id,name,subtype,approximate_count_lower_bound,approximate_count_upper_bound,operation_status,delivery_status";

/// Meta's breakdown of `by`, and the row fields its key is made of.
fn cut(by: AdBreakdown) -> (&'static str, &'static [&'static str]) {
    const HOUR: &str = "hourly_stats_aggregated_by_advertiser_time_zone";
    match by {
        AdBreakdown::Hour => (HOUR, &[HOUR]),
        AdBreakdown::Placement => (
            "publisher_platform,platform_position",
            &["publisher_platform", "platform_position"],
        ),
        AdBreakdown::Age => ("age", &["age"]),
        AdBreakdown::Gender => ("gender", &["gender"]),
        AdBreakdown::AgeGender => ("age,gender", &["age", "gender"]),
        AdBreakdown::Country => ("country", &["country"]),
        AdBreakdown::Device => ("impression_device", &["impression_device"]),
    }
}

/// The key of `row` cut `by`: its fields joined with `:`; an hour (`"13:00:00 - 13:59:59"`) as
/// its number.
fn key(row: &Value, by: AdBreakdown, fields: &[&str]) -> Option<String> {
    let parts: Option<Vec<&str>> = fields.iter().map(|f| row[*f].as_str()).collect();
    let parts = parts?;
    if by == AdBreakdown::Hour {
        let hour: u8 = parts[0].get(..2)?.parse().ok()?;
        return (hour < 24).then(|| hour.to_string());
    }
    Some(parts.join(":"))
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn breakdown(
    c: &MetaConnector,
    cred: &Credential,
    public: &Value,
    campaign_id: &str,
    objective: AdObjective,
    by: AdBreakdown,
    since: Date,
    until: Date,
) -> Result<Vec<AdBreakdownRow>, ConnectorError> {
    node(campaign_id)?;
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
    let (breakdowns, fields) = cut(by);
    let range = json!({"since":since.to_string(),"until":until.to_string()}).to_string();
    let rows = c
        .graph_pages_checked(
            &app,
            ads_token(cred)?,
            &[campaign_id, "insights"],
            &[
                ("level", "campaign"),
                ("time_range", &range),
                ("breakdowns", breakdowns),
                ("fields", INSIGHT_FIELDS),
            ],
        )
        .await?;
    rows.iter()
        .map(|row| {
            Ok(AdBreakdownRow {
                key: key(row, by, fields).ok_or_else(|| missing("breakdown key"))?,
                spend_minor: optional_money(&row["spend"], context.minor_unit_exponent)?,
                impressions: optional_counter(&row["impressions"])?,
                clicks: optional_counter(&row["clicks"])?,
                results: results_of(row, objective)?,
            })
        })
        .collect()
}

/// Jeeta's word for Meta's audience `subtype`.
fn audience_kind(subtype: &str) -> String {
    match subtype {
        "CUSTOM" => "custom".to_owned(),
        "LOOKALIKE" => "lookalike".to_owned(),
        "ENGAGEMENT" | "IG_BUSINESS" | "FB_EVENT" | "VIDEO" | "LEAD_GENERATION" => {
            "engagement".to_owned()
        }
        "WEBSITE" => "website".to_owned(),
        "APP" => "app".to_owned(),
        other => other.to_ascii_lowercase(),
    }
}

fn audience(row: &Value) -> Option<SavedAudience> {
    let count = |field: &str| integer(&row[field]).filter(|n| *n >= 0);
    // Meta's delivery status 200 is an audience an ad set can use.
    let delivery = integer(&row["delivery_status"]["code"]);
    Some(SavedAudience {
        id: text(&row["id"]).filter(|id| node(id).is_ok())?,
        name: row["name"].as_str().unwrap_or_default().to_owned(),
        kind: audience_kind(row["subtype"].as_str().unwrap_or("other")),
        people_min: count("approximate_count_lower_bound"),
        people_max: count("approximate_count_upper_bound"),
        usable: delivery.map(|code| code == 200),
        state: row["delivery_status"]["description"]
            .as_str()
            .or_else(|| row["operation_status"]["description"].as_str())
            .map(str::to_owned),
    })
}

pub(crate) async fn audiences(
    c: &MetaConnector,
    cred: &Credential,
    public: &Value,
) -> Result<Vec<SavedAudience>, ConnectorError> {
    let app = c.ads_app()?;
    let rows = c
        .graph_pages_checked(
            &app,
            ads_token(cred)?,
            &[&act(public)?, "customaudiences"],
            &[("fields", AUDIENCE_FIELDS), ("limit", "100")],
        )
        .await?;
    Ok(rows.iter().filter_map(audience).collect())
}

fn watched_event(watched: VideoWatched) -> &'static str {
    match watched {
        VideoWatched::Seconds3 => "video_watched",
        VideoWatched::Seconds10 => "video_view_10s",
        VideoWatched::Seconds15 => "video_view_15s",
        VideoWatched::Percent25 => "video_view_25_percent",
        VideoWatched::Percent50 => "video_view_50_percent",
        VideoWatched::Percent75 => "video_view_75_percent",
        VideoWatched::Percent95 => "video_completed",
    }
}

/// The body of an audience made by rule: whoever did `event` (anything, when unset) at `source`
/// in the last `days` days. Meta takes no `subtype` with such a rule.
fn people_who(name: &str, id: &str, source: &str, days: u16, event: Option<&str>) -> Value {
    let mut rule = json!({
        "event_sources": [{"id": id, "type": source}],
        "retention_seconds": u32::from(days) * 86_400,
    });
    if let Some(event) = event {
        rule["filter"] = json!({
            "operator": "and",
            "filters": [{"field": "event", "operator": "eq", "value": event}],
        });
    }
    json!({
        "name": name,
        "prefill": true,
        "rule": {"inclusions": {"operator": "or", "rules": [rule]}},
    })
}

/// How many people a campaign reached, each once: an insights row over the whole range.
pub(crate) async fn reach(
    c: &MetaConnector,
    cred: &Credential,
    public: &Value,
    campaign_id: &str,
    since: Date,
    until: Date,
) -> Result<Option<AdReach>, ConnectorError> {
    let app = c.ads_app()?;
    act(public)?;
    let range = json!({"since":since.to_string(),"until":until.to_string()}).to_string();
    let answer = c
        .graph_get(
            &app,
            ads_token(cred)?,
            &[node(campaign_id)?, "insights"],
            &[
                ("level", "campaign"),
                ("time_range", &range),
                ("fields", "reach,impressions"),
            ],
        )
        .await?;
    let row = &answer["data"][0];
    Ok(optional_counter(&row["reach"])?
        .zip(optional_counter(&row["impressions"])?)
        .map(|(reach, impressions)| AdReach { reach, impressions }))
}

/// The most pixels of one account that are read.
const MAX_PIXELS: usize = 5;

/// How many events of each name `answer` counts: Meta answers hour by hour.
fn event_counts(answer: &Value) -> BTreeMap<String, i64> {
    let mut out = BTreeMap::new();
    for hour in answer["data"].as_array().into_iter().flatten() {
        for row in hour["data"].as_array().into_iter().flatten() {
            if let (Some(event), Some(n)) = (row["value"].as_str(), integer(&row["count"])) {
                *out.entry(event.to_owned()).or_default() += n.max(0);
            }
        }
    }
    out
}

/// How well each event's server copy matches people, in tenths, of a dataset quality answer.
fn match_scores(answer: &Value) -> BTreeMap<String, u8> {
    answer["web"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let score = row["event_match_quality"]["composite_score"].as_f64()?;
            let tenths = (score * 10.0).round();
            (0.0..=100.0)
                .contains(&tenths)
                .then(|| Some((row["event_name"].as_str()?.to_owned(), tenths as u8)))?
        })
        .collect()
}

pub(crate) async fn site_signals(
    c: &MetaConnector,
    cred: &Credential,
    public: &Value,
    since: OffsetDateTime,
) -> Result<Vec<SiteSignal>, ConnectorError> {
    let app = c.ads_app()?;
    let token = ads_token(cred)?;
    let pixels = c
        .graph_get(
            &app,
            token,
            &[&act(public)?, "adspixels"],
            &[("fields", "id,name")],
        )
        .await?;
    let since = since.unix_timestamp().to_string();
    let mut out = Vec::new();
    for pixel in pixels["data"]
        .as_array()
        .into_iter()
        .flatten()
        .take(MAX_PIXELS)
    {
        let Some(id) = text(&pixel["id"]).filter(|id| node(id).is_ok()) else {
            continue;
        };
        let counted = async |source: &str| {
            c.graph_get(
                &app,
                token,
                &[&id, "stats"],
                &[
                    ("aggregation", "event"),
                    ("event_source", source),
                    ("start_time", &since),
                ],
            )
            .await
            .map(|answer| event_counts(&answer))
        };
        let browser = counted("WEB_ONLY").await?;
        let server = counted("SERVER_ONLY").await?;
        // The score takes a right on the dataset the account may not have: then it is unknown.
        let scores = c
            .graph_get(
                &app,
                token,
                &["dataset_quality"],
                &[
                    ("dataset_id", id.as_str()),
                    ("fields", "web{event_match_quality,event_name}"),
                ],
            )
            .await
            .map(|answer| match_scores(&answer))
            .unwrap_or_default();
        let names: BTreeSet<&String> = browser.keys().chain(server.keys()).collect();
        out.push(SiteSignal {
            name: pixel["name"].as_str().unwrap_or_default().to_owned(),
            events: names
                .into_iter()
                .map(|event| SiteEvent {
                    event: event.clone(),
                    browser: browser.get(event).copied().unwrap_or(0),
                    server: server.get(event).copied().unwrap_or(0),
                    match_score: scores.get(event).copied(),
                })
                .collect(),
            id,
        });
    }
    Ok(out)
}

/// The body that makes audience `name` of `spec`.
pub(crate) fn audience_body(name: &str, spec: &AudienceSpec) -> Result<Value, ConnectorError> {
    match spec {
        AudienceSpec::VideoViewers { videos, watched } => {
            if videos.is_empty() {
                return Err(ConnectorError::permanent("a video audience needs a video"));
            }
            let event = watched_event(*watched);
            let rule: Vec<Value> = videos
                .iter()
                .map(|v| Ok(json!({"object_id": node(v)?, "event_name": event})))
                .collect::<Result<_, ConnectorError>>()?;
            Ok(json!({
                "name": name,
                "subtype": "ENGAGEMENT",
                "prefill": true,
                "rule": rule,
            }))
        }
        AudienceSpec::Lookalike {
            source_id,
            country,
            percent,
        } => {
            node(source_id)?;
            if !(1..=10).contains(percent)
                || country.len() != 2
                || !country.bytes().all(|b| b.is_ascii_uppercase())
            {
                return Err(ConnectorError::permanent(
                    "a lookalike takes 1 to 10 percent of a country",
                ));
            }
            Ok(json!({
                "name": name,
                "subtype": "LOOKALIKE",
                "origin_audience_id": source_id,
                "lookalike_spec": {"ratio": f64::from(*percent) / 100.0, "country": country},
            }))
        }
        AudienceSpec::SiteVisitors { pixel_id, days } => {
            Ok(people_who(name, node(pixel_id)?, "pixel", *days, None))
        }
        AudienceSpec::MessageWriters {
            account_id,
            instagram,
            days,
        } => {
            let (source, event) = if *instagram {
                ("ig_business", "ig_user_messaged_business")
            } else {
                ("page", "page_messaged")
            };
            Ok(people_who(
                name,
                node(account_id)?,
                source,
                *days,
                Some(event),
            ))
        }
        AudienceSpec::CustomerList => Ok(json!({
            "name": name,
            "subtype": "CUSTOM",
            "customer_file_source": "USER_PROVIDED_ONLY",
        })),
    }
}

/// The most members Meta takes in one request.
const FILL_BATCH: usize = 10_000;

fn sha256(value: &Option<String>) -> Result<&str, ConnectorError> {
    match value.as_deref() {
        None => Ok(""),
        Some(hash)
            if hash.len() == 64
                && hash
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) =>
        {
            Ok(hash)
        }
        Some(_) => Err(ConnectorError::permanent(
            "an audience member is not a SHA-256 hash",
        )),
    }
}

/// The body of batch `seq` (from 1) of `batches` of one sending: Meta's multi-key rows, an empty
/// string for the key a member lacks.
pub(crate) fn fill_body(
    session: u64,
    seq: usize,
    batches: usize,
    total: usize,
    members: &[HashedContact],
) -> Result<Value, ConnectorError> {
    let data: Vec<Value> = members
        .iter()
        .map(|m| Ok(json!([sha256(&m.email_sha256)?, sha256(&m.phone_sha256)?])))
        .collect::<Result<_, ConnectorError>>()?;
    Ok(json!({
        "session": {
            "session_id": session,
            "batch_seq": seq,
            "last_batch_flag": seq == batches,
            "estimated_num_total": total,
        },
        "payload": {"schema": ["EMAIL", "PHONE"], "data": data},
    }))
}

pub(crate) async fn fill_audience(
    c: &MetaConnector,
    cred: &Credential,
    public: &Value,
    audience_id: &str,
    session: u64,
    members: &[HashedContact],
    replace: bool,
) -> Result<AudienceFill, ConnectorError> {
    let app = c.ads_app()?;
    act(public)?;
    let audience = node(audience_id)?;
    if members.is_empty() {
        return Err(ConnectorError::permanent("an audience needs a member"));
    }
    let edge = if replace { "usersreplace" } else { "users" };
    let batches = members.len().div_ceil(FILL_BATCH);
    let mut fill = AudienceFill::default();
    for (i, batch) in members.chunks(FILL_BATCH).enumerate() {
        let answer = c
            .graph_post(
                &app,
                ads_token(cred)?,
                &[audience, edge],
                &[],
                fill_body(session, i + 1, batches, members.len(), batch)?,
            )
            .await?;
        // Meta answers each batch with the session's running totals.
        fill.received = integer(&answer["num_received"])
            .and_then(|n| u64::try_from(n).ok())
            .unwrap_or(fill.received);
        fill.invalid = integer(&answer["num_invalid_entries"])
            .and_then(|n| u64::try_from(n).ok())
            .unwrap_or(fill.invalid);
    }
    Ok(fill)
}

pub(crate) async fn create_audience(
    c: &MetaConnector,
    cred: &Credential,
    public: &Value,
    name: &str,
    spec: &AudienceSpec,
) -> Result<String, ConnectorError> {
    let app = c.ads_app()?;
    let row = c
        .graph_post_once(
            &app,
            ads_token(cred)?,
            &[&act(public)?, "customaudiences"],
            &[],
            audience_body(name, spec)?,
        )
        .await?;
    text(&row["id"])
        .filter(|id| node(id).is_ok())
        .ok_or_else(|| ConnectorError::unknown("Meta creation returned no valid object id"))
}

/// The account's controls as Meta holds them: `(audience_controls, excluded placements)`.
async fn controls(
    c: &MetaConnector,
    cred: &Credential,
    public: &Value,
) -> Result<(Option<Value>, Vec<String>), ConnectorError> {
    let app = c.ads_app()?;
    let answer = c
        .graph_get(
            &app,
            ads_token(cred)?,
            &[&act(public)?, "account_controls"],
            &[("fields", "audience_controls,placement_controls")],
        )
        .await?;
    let first = &answer["data"][0];
    let mut excluded: Vec<String> = first["placement_controls"]["placement_exclusions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| p.as_str())
        .map(str::to_ascii_lowercase)
        .collect();
    excluded.sort();
    excluded.dedup();
    let audience = first.get("audience_controls").filter(|a| a.is_object());
    Ok((audience.cloned(), excluded))
}

fn options() -> Vec<String> {
    PLACEMENT_OPTIONS.iter().map(|p| (*p).to_owned()).collect()
}

pub(crate) async fn placement_controls(
    c: &MetaConnector,
    cred: &Credential,
    public: &Value,
) -> Result<PlacementControls, ConnectorError> {
    let (_, excluded) = controls(c, cred, public).await?;
    Ok(PlacementControls {
        excluded,
        options: options(),
    })
}

/// Sets the account's excluded placements. Meta takes the account's audience controls in the
/// same write: those it holds are sent back as they are, so this changes the placements alone.
pub(crate) async fn set_placement_controls(
    c: &MetaConnector,
    cred: &Credential,
    public: &Value,
    excluded: &[String],
) -> Result<PlacementControls, ConnectorError> {
    if let Some(unknown) = excluded
        .iter()
        .find(|p| !PLACEMENT_OPTIONS.contains(&p.as_str()))
    {
        return Err(ConnectorError::permanent(format!(
            "an account cannot rule out the placement {unknown:?}"
        )));
    }
    let (audience, _) = controls(c, cred, public).await?;
    let app = c.ads_app()?;
    let body = json!({
        "audience_controls": audience.unwrap_or_else(|| json!({})),
        "placement_controls": {"placement_exclusions": excluded},
    });
    let answer = c
        .graph_post_once(
            &app,
            ads_token(cred)?,
            &[&act(public)?, "account_controls"],
            &[],
            body,
        )
        .await?;
    if answer["success"] == json!(false) {
        return Err(ConnectorError::permanent(format!(
            "Meta did not take the account's controls: {}",
            answer["error_message"]
                .as_str()
                .unwrap_or("no reason given")
        )));
    }
    placement_controls(c, cred, public).await
}

/// What an ad set's `targeting` says of where it is shown.
pub(crate) fn applied(targeting: &Value) -> AppliedPlacements {
    let mut platforms: Vec<String> = targeting["publisher_platforms"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| p.as_str())
        .map(str::to_owned)
        .collect();
    platforms.sort();
    let mut positions = Vec::new();
    for (field, value) in targeting.as_object().into_iter().flatten() {
        let Some(platform) = field.strip_suffix("_positions") else {
            continue;
        };
        for position in value.as_array().into_iter().flatten() {
            if let Some(position) = position.as_str() {
                positions.push(format!("{platform}:{position}"));
            }
        }
    }
    positions.sort();
    AppliedPlacements {
        automatic: platforms.is_empty(),
        platforms,
        positions,
    }
}

pub(crate) async fn applied_placements(
    c: &MetaConnector,
    cred: &Credential,
    public: &Value,
    adset_id: &str,
) -> Result<AppliedPlacements, ConnectorError> {
    let app = c.ads_app()?;
    let row = c
        .graph_get(
            &app,
            ads_token(cred)?,
            &[node(adset_id)?],
            &[("fields", "account_id,targeting")],
        )
        .await?;
    check_campaign_account(&row, &act(public)?)?;
    Ok(applied(&row["targeting"]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_visited_the_site_or_wrote_is_found_by_rule() {
        let site = audience_body(
            "Site",
            &AudienceSpec::SiteVisitors {
                pixel_id: "77".into(),
                days: 30,
            },
        )
        .unwrap();
        assert_eq!(
            site["rule"]["inclusions"]["rules"],
            json!([{"event_sources":[{"id":"77","type":"pixel"}],"retention_seconds":2_592_000}])
        );
        let wrote = audience_body(
            "Yazanlar",
            &AudienceSpec::MessageWriters {
                account_id: "88".into(),
                instagram: true,
                days: 90,
            },
        )
        .unwrap();
        let rule = &wrote["rule"]["inclusions"]["rules"][0];
        assert_eq!(rule["event_sources"][0]["type"], "ig_business");
        assert_eq!(
            rule["filter"]["filters"][0]["value"],
            "ig_user_messaged_business"
        );
        assert!(wrote.get("subtype").is_none());
    }

    #[test]
    fn a_pixels_events_are_added_up_over_the_hours() {
        let counts = event_counts(&json!({"data":[
            {"start_time":"a","aggregation":"event","data":[{"value":"PageView","count":3}]},
            {"start_time":"b","aggregation":"event","data":[{"value":"PageView","count":"4"},{"value":"Purchase","count":1}]}
        ]}));
        assert_eq!(counts["PageView"], 7);
        assert_eq!(counts["Purchase"], 1);
        let scores = match_scores(&json!({"web":[
            {"event_name":"Purchase","event_match_quality":{"composite_score":8.2}},
            {"event_name":"PageView"}
        ]}));
        assert_eq!(scores.len(), 1);
        assert_eq!(scores["Purchase"], 82);
    }

    #[test]
    fn a_customer_list_is_made_empty_and_filled_with_hashes_only() {
        assert_eq!(
            audience_body("Müşteriler", &AudienceSpec::CustomerList).unwrap(),
            json!({"name":"Müşteriler","subtype":"CUSTOM","customer_file_source":"USER_PROVIDED_ONLY"})
        );
        let hash = "a".repeat(64);
        let members = [
            HashedContact {
                email_sha256: Some(hash.clone()),
                phone_sha256: None,
            },
            HashedContact {
                email_sha256: None,
                phone_sha256: Some(hash.clone()),
            },
        ];
        assert_eq!(
            fill_body(7, 2, 2, 12_000, &members).unwrap(),
            json!({"session":{"session_id":7,"batch_seq":2,"last_batch_flag":true,"estimated_num_total":12_000},
                   "payload":{"schema":["EMAIL","PHONE"],"data":[[hash,""],["",hash]]}})
        );
        assert_eq!(
            fill_body(7, 1, 2, 12_000, &members[..1]).unwrap()["session"]["last_batch_flag"],
            false
        );
        // What is not a hash never goes: a value itself, or capitals.
        for bad in ["ada@example.com".to_owned(), "A".repeat(64)] {
            let member = HashedContact {
                email_sha256: Some(bad),
                phone_sha256: None,
            };
            assert!(fill_body(1, 1, 1, 1, &[member]).is_err());
        }
    }

    #[test]
    fn keys_join_their_fields_and_an_hour_is_its_number() {
        let (_, fields) = cut(AdBreakdown::Hour);
        let row = json!({"hourly_stats_aggregated_by_advertiser_time_zone": "13:00:00 - 13:59:59"});
        assert_eq!(key(&row, AdBreakdown::Hour, fields).as_deref(), Some("13"));
        let (names, fields) = cut(AdBreakdown::Placement);
        assert_eq!(names, "publisher_platform,platform_position");
        let row =
            json!({"publisher_platform": "instagram", "platform_position": "instagram_reels"});
        assert_eq!(
            key(&row, AdBreakdown::Placement, fields).as_deref(),
            Some("instagram:instagram_reels")
        );
        assert_eq!(key(&json!({}), AdBreakdown::Age, &["age"]), None);
    }

    #[test]
    fn audience_bodies() {
        let viewers = audience_body(
            "Izleyenler",
            &AudienceSpec::VideoViewers {
                videos: vec!["111".into(), "222".into()],
                watched: VideoWatched::Percent50,
            },
        )
        .unwrap();
        assert_eq!(viewers["subtype"], "ENGAGEMENT");
        assert_eq!(
            viewers["rule"],
            json!([{"object_id":"111","event_name":"video_view_50_percent"},
                   {"object_id":"222","event_name":"video_view_50_percent"}])
        );
        let alike = audience_body(
            "Benzer",
            &AudienceSpec::Lookalike {
                source_id: "333".into(),
                country: "TR".into(),
                percent: 3,
            },
        )
        .unwrap();
        assert_eq!(alike["origin_audience_id"], "333");
        assert_eq!(
            alike["lookalike_spec"].to_string(),
            r#"{"country":"TR","ratio":0.03}"#
        );
        for (country, percent) in [("tr", 1), ("TR", 0), ("TR", 11), ("TUR", 1)] {
            let spec = AudienceSpec::Lookalike {
                source_id: "333".into(),
                country: country.into(),
                percent,
            };
            assert!(audience_body("x", &spec).is_err(), "{country} {percent}");
        }
    }

    #[test]
    fn applied_placements_are_read_from_targeting() {
        let named = applied(&json!({
            "publisher_platforms": ["instagram", "facebook"],
            "instagram_positions": ["reels", "story"],
            "facebook_positions": ["feed"],
        }));
        assert!(!named.automatic);
        assert_eq!(named.platforms, ["facebook", "instagram"]);
        assert_eq!(
            named.positions,
            ["facebook:feed", "instagram:reels", "instagram:story"]
        );
        assert!(applied(&json!({"geo_locations": {}})).automatic);
    }
}

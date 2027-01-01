//! The past-results module (`results.*`, migration `0080_results`): which ad, post or channel
//! really brings what the workspace wants, and what is learned from it.
//!
//! The module reads what its connections bring, never a module named in code
//! (`flow::arrived`): `result` records (an ad's spend, reach, clicks and the platform's own
//! count of results, per finished day; a post's measurements) and `sale` records (a sale with
//! where its customer came from, `first_touch`). [`compare`] puts them side by side per source
//! over the workspace's window and measures each by the workspace's goal ([`goal_set`]):
//! revenue, sales, leads or conversations.
//!
//! The rule lives here, not in an agent's instructions: a source is called better than another
//! only on enough results. [`compare`] names a leader only among sources that each reached the
//! goal's sample, and [`insight_write`] refuses an insight that names a source below it
//! (`small_sample`). An insight flows on as a `learning` record (Fikir ve kampanya weighs its
//! ideas by it).
//!
//! [`reviews`] are what is written of it on fixed days (the monthly report, the account audit, …),
//! `facts` the numbers they stand on, `mail` and [`share`] how they reach people, [`site`] what
//! the posts bring to the business's own site, `watch`
//! what those people should know the same day.
//!
//! Everything needs `flow.work`: the module's worker, whoever sits in it, reads, sets the goal
//! and writes what it learned.

use crate::usecases::social;
use std::collections::{BTreeMap, BTreeSet};

use jt_studio::PublicationId;
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

pub mod attribution;
pub(crate) mod facts;
pub mod learning;
pub(crate) mod mail;
pub mod measure;
pub mod numbers;
pub(crate) mod others;
pub mod reviews;
pub mod share;
pub mod site;
pub(crate) mod watch;

use super::flow::{self, RecordOut, kind};
use super::{Deps, invalid, ledger_entry};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::flow::MAX_FLOW_PAGE;
use crate::ports::results::GoalRow;
use crate::ports::{CapabilityFilter, TenantRepos};
use crate::usecases::modules::RESULTS;

/// What a workspace may measure its sources by.
pub const GOALS: &[&str] = &["revenue", "sales", "leads", "conversations"];
/// The goal of a workspace that set none.
pub const DEFAULT_GOAL: &str = "sales";
/// The sample of a workspace that set none.
pub const DEFAULT_MIN_SAMPLE: u32 = 20;
/// The window of a workspace that set none, in days.
pub const DEFAULT_WINDOW_DAYS: u32 = 30;
/// The most sources one comparison lists.
pub const MAX_SOURCES: usize = 50;

fn refused(reason: &str, message: &str, details: Value) -> AppError {
    let mut d = json!({ "reason": reason });
    if let (Some(d), Value::Object(more)) = (d.as_object_mut(), details) {
        d.extend(more);
    }
    AppError::conflict_with(message, d)
}

/// The workspace's goal.
#[derive(Clone, Debug, Serialize)]
pub struct GoalOut {
    pub goal: String,
    pub min_sample: u32,
    pub window_days: u32,
    /// Whether the workspace set it (otherwise these are the defaults).
    pub set: bool,
    /// The goals it may choose from.
    pub goals: Vec<&'static str>,
}

async fn goal_of(repos: &mut dyn TenantRepos) -> Result<(GoalRow, bool), AppError> {
    Ok(match repos.results().goal().await? {
        Some(g) => (g, true),
        None => (
            GoalRow {
                goal: DEFAULT_GOAL.into(),
                min_sample: DEFAULT_MIN_SAMPLE,
                window_days: DEFAULT_WINDOW_DAYS,
                updated_at: OffsetDateTime::UNIX_EPOCH,
            },
            false,
        ),
    })
}

fn goal_out(g: GoalRow, set: bool) -> GoalOut {
    GoalOut {
        goal: g.goal,
        min_sample: g.min_sample,
        window_days: g.window_days,
        set,
        goals: GOALS.to_vec(),
    }
}

/// The workspace's goal, or the defaults before it set one.
pub async fn goal_get(deps: &Deps, ctx: &Ctx) -> Result<GoalOut, AppError> {
    ctx.require(Permission::FlowWork)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let (g, set) = goal_of(repos.as_mut()).await?;
    Ok(goal_out(g, set))
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoalSetInput {
    /// `revenue`, `sales`, `leads` or `conversations`; unchanged when left out.
    #[serde(default)]
    pub goal: Option<String>,
    /// Results a source needs before it may be called better: 3 to 1000.
    #[serde(default)]
    pub min_sample: Option<u32>,
    /// Days compared: 7 to 180.
    #[serde(default)]
    pub window_days: Option<u32>,
}

/// Sets what the workspace measures its sources by; what is left out stays as it was.
pub async fn goal_set(deps: &Deps, ctx: &Ctx, input: GoalSetInput) -> Result<GoalOut, AppError> {
    ctx.require(Permission::FlowWork)?;
    if let Some(g) = &input.goal
        && !GOALS.contains(&g.as_str())
    {
        return Err(invalid("goal", "revenue, sales, leads or conversations"));
    }
    if input.min_sample.is_some_and(|n| !(3..=1000).contains(&n)) {
        return Err(invalid("min_sample", "3 to 1000"));
    }
    if input.window_days.is_some_and(|n| !(7..=180).contains(&n)) {
        return Err(invalid("window_days", "7 to 180"));
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let (mut g, _) = goal_of(repos.as_mut()).await?;
    if let Some(v) = input.goal {
        g.goal = v;
    }
    if let Some(v) = input.min_sample {
        g.min_sample = v;
    }
    if let Some(v) = input.window_days {
        g.window_days = v;
    }
    g.updated_at = ctx.now;
    repos.results().save_goal(&g).await?;
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "results.goal.set",
            "workspace",
            ctx.workspace_id,
            json!({ "goal": g.goal, "min_sample": g.min_sample, "window_days": g.window_days }),
        )?)
        .await?;
    repos.commit().await?;
    Ok(goal_out(g, true))
}

/// One source compared: an ad, a post, a channel or the sales whose source is not known.
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct SourceRow {
    /// `ad:<platform id>`, `post:<id>`, `channel:<name>` or `unknown`.
    pub source: String,
    /// `ad`, `post`, `channel` or `unknown`.
    pub kind: String,
    /// What it is called, as its records named it.
    pub label: String,
    /// The module (or outside producer) whose records measured it.
    pub measured_by: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spent_minor: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub impressions: Option<i64>,
    /// How many accounts saw a post, as its platform counted them last.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reach: Option<i64>,
    /// What people did with a post (likes, comments, saves, shares), as counted last.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engagements: Option<i64>,
    /// Of those, its comments.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comments: Option<i64>,
    /// Its saves and shares.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saves: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shares: Option<i64>,
    /// The follows and profile visits it brought, where the platform says so.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub follows: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile_visits: Option<i64>,
    /// A story's: how many left the stories at it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exits: Option<i64>,
    /// What those counters say beside the people reached, the account's own posts and accounts
    /// of its size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub post: Option<numbers::PostView>,
    /// Where a post can be seen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// When a post went out.
    #[serde(
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    pub published_at: Option<OffsetDateTime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clicks: Option<i64>,
    /// The platform's own count of results (conversations started, leads: what the campaign
    /// was built for).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub results: Option<i64>,
    /// Sales traced to it (their first touch).
    pub sales: i64,
    /// What those sales brought, in the currency's smallest unit.
    pub revenue_minor: i64,
    /// Of its sales, those reported back to the ad platform (advertising's `used` mark).
    #[serde(skip_serializing_if = "is_zero")]
    pub sales_reported: i64,
    /// Of its sales, those still waiting to be reported (no mark of advertising yet).
    #[serde(skip_serializing_if = "is_zero")]
    pub sales_report_waiting: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    /// The goal's count for it: sales for revenue and sales, platform results for leads and
    /// conversations.
    pub sample: i64,
    /// Whether the sample reached the workspace's minimum.
    pub enough: bool,
    /// The goal's value: revenue, sales or results.
    pub value: i64,
    /// The goal's value per 100 of spend (in the smallest unit), when something was spent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_per_100_spent: Option<f64>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Totals {
    pub spent_minor: i64,
    pub results: i64,
    pub sales: i64,
    pub revenue_minor: i64,
    /// Sales whose source is not known.
    pub untraced_sales: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct CompareOut {
    pub goal: String,
    pub min_sample: u32,
    pub window_days: u32,
    #[serde(with = "time::serde::rfc3339")]
    pub since: OffsetDateTime,
    /// The sources, the most valuable first.
    pub sources: Vec<SourceRow>,
    pub totals: Totals,
    /// The posts by account and format, each format's middle post.
    pub formats: Vec<numbers::FormatRow>,
    /// Each account that posts, week by week over the last 13 weeks, whatever the window.
    pub accounts: Vec<facts::Growth>,
    /// The source that brings the most of the goal per spend, among paid sources that each
    /// reached the sample; none while fewer than two did.
    pub leader: Option<String>,
    /// Why there is no leader: `small_sample` or `nothing_to_compare`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_leader: Option<String>,
    /// How many records it was read from.
    pub records: usize,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompareInput {
    /// Days compared: 7 to 180; the workspace's window when left out.
    #[serde(default)]
    pub window_days: Option<u32>,
}

fn is_zero(n: &i64) -> bool {
    *n == 0
}

fn num(v: &Value, key: &str) -> Option<i64> {
    v.get(key).and_then(Value::as_i64)
}
fn txt<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}
fn add(slot: &mut Option<i64>, v: Option<i64>) {
    if let Some(v) = v {
        *slot = Some(slot.unwrap_or(0) + v);
    }
}

/// A result record's source, kind and label.
fn result_source(r: &RecordOut) -> Option<(String, &'static str, String)> {
    let d = &r.data;
    // A campaign's whole total repeats its ads' days: only the days count.
    if txt(d, "scope") == Some("campaign") {
        return None;
    }
    let label = r
        .title
        .rsplit_once(" · ")
        .map_or(r.title.as_str(), |(head, _)| head)
        .to_owned();
    if let Some(ad) = txt(d, "ad_id") {
        return Some((format!("ad:{ad}"), "ad", label));
    }
    txt(d, "publication_id")
        .or_else(|| txt(d, "post_id"))
        .map(|p| (format!("post:{p}"), "post", label.clone()))
        // A result given by hand or by another source names its channel, else its own title.
        .or_else(|| txt(d, "channel").map(|c| (format!("channel:{c}"), "channel", c.to_owned())))
        .or_else(|| {
            r.producer
                .starts_with(crate::ports::flow::GIVEN)
                .then(|| (format!("given:{label}"), "given", label))
        })
}

/// A sale record's source, kind and label: its first touch, or the channel the record itself
/// names (a sale given by hand).
fn sale_source(r: &RecordOut) -> (String, &'static str, String) {
    let Some(t) = r
        .data
        .get("first_touch")
        .filter(|t| t.is_object())
        .or_else(|| r.data.get("channel").map(|_| &r.data))
    else {
        return ("unknown".into(), "unknown", String::new());
    };
    let label = txt(t, "headline").unwrap_or_default().to_owned();
    if let Some(ad) = txt(t, "ad_id") {
        return (format!("ad:{ad}"), "ad", label);
    }
    if let Some(p) = txt(t, "post_id") {
        return (format!("post:{p}"), "post", label);
    }
    match txt(t, "channel") {
        Some(c) => (format!("channel:{c}"), "channel", c.to_owned()),
        None => ("unknown".into(), "unknown", String::new()),
    }
}

fn row<'a>(
    rows: &'a mut BTreeMap<String, SourceRow>,
    (source, kind, label): (String, &'static str, String),
    producer: &str,
) -> &'a mut SourceRow {
    let r = rows.entry(source.clone()).or_insert_with(|| SourceRow {
        source,
        kind: kind.into(),
        ..SourceRow::default()
    });
    if r.label.is_empty() && !label.is_empty() {
        r.label = label;
    }
    if !r.measured_by.iter().any(|p| p == producer) {
        r.measured_by.push(producer.to_owned());
    }
    r
}

/// A post is measured again as it ages (24 hours, 72 hours, 7 days), each time its whole count so
/// far: of each post only the last of those counts. Answers the records an older one of the same
/// post repeats.
fn outdated(records: &[RecordOut]) -> BTreeSet<Uuid> {
    let mut last: BTreeMap<String, ((u8, OffsetDateTime), Uuid)> = BTreeMap::new();
    let mut old = BTreeSet::new();
    for r in records.iter().filter(|r| r.kind == kind::RESULT) {
        let age = match txt(&r.data, "window") {
            Some("hours24") => 1,
            Some("hours72") => 2,
            Some("days7") => 3,
            _ => continue,
        };
        let Some((source, "post", _)) = result_source(r) else {
            continue;
        };
        let new = ((age, r.created_at), r.id);
        match last.get_mut(&source) {
            Some(held) if held.0 >= new.0 => {
                old.insert(r.id);
            }
            Some(held) => {
                old.insert(held.1);
                *held = new;
            }
            None => {
                last.insert(source, new);
            }
        }
    }
    old
}

/// Puts `records` side by side per source and measures each by `goal`.
pub fn tally(records: &[RecordOut], goal: &GoalRow) -> (Vec<SourceRow>, Totals) {
    let mut rows: BTreeMap<String, SourceRow> = BTreeMap::new();
    let mut totals = Totals::default();
    let old = outdated(records);
    for r in records.iter().filter(|r| !old.contains(&r.id)) {
        match r.kind.as_str() {
            kind::RESULT => {
                let Some(src) = result_source(r) else {
                    continue;
                };
                let m = r.data.get("metrics").cloned().unwrap_or(Value::Null);
                let row = row(&mut rows, src, &r.producer);
                add(&mut row.spent_minor, num(&m, "spent_minor"));
                add(
                    &mut row.impressions,
                    num(&m, "impressions").or(num(&m, "reach")),
                );
                if row.kind == "post" {
                    add(
                        &mut row.reach,
                        num(&m, "reach").or(num(&m, "post_total_media_view_unique")),
                    );
                    add(
                        &mut row.engagements,
                        num(&m, "engagements").or(num(&m, "total_interactions")),
                    );
                    add(&mut row.comments, num(&m, "comments"));
                    add(&mut row.saves, num(&m, "saved"));
                    add(&mut row.shares, num(&m, "shares"));
                    add(&mut row.follows, num(&m, "follows"));
                    add(&mut row.profile_visits, num(&m, "profile_visits"));
                    add(&mut row.exits, num(&m, "exits"));
                }
                add(&mut row.clicks, num(&m, "clicks"));
                add(&mut row.results, num(&m, "results"));
                if row.currency.is_none() {
                    row.currency = txt(&m, "currency").map(str::to_owned);
                }
                totals.spent_minor += num(&m, "spent_minor").unwrap_or(0);
                totals.results += num(&m, "results").unwrap_or(0);
            }
            kind::SALE => {
                let src = sale_source(r);
                let unknown = src.1 == "unknown";
                let amount = num(&r.data, "amount_minor").unwrap_or(0);
                let currency = txt(&r.data, "currency").map(str::to_owned);
                let row = row(&mut rows, src, &r.producer);
                row.sales += 1;
                totals.sales += 1;
                if unknown {
                    totals.untraced_sales += 1;
                }
                // A sale in another currency than the source's counts as a sale, not as money.
                if row.currency.is_none() {
                    row.currency.clone_from(&currency);
                }
                if currency == row.currency {
                    row.revenue_minor += amount;
                    totals.revenue_minor += amount;
                }
            }
            _ => {}
        }
    }
    let mut out: Vec<SourceRow> = rows
        .into_values()
        .map(|mut r| {
            let results = r.results.unwrap_or(0);
            (r.sample, r.value) = match goal.goal.as_str() {
                "revenue" => (r.sales, r.revenue_minor),
                "leads" | "conversations" => (results, results),
                _ => (r.sales, r.sales),
            };
            r.enough = r.sample >= i64::from(goal.min_sample);
            r.value_per_100_spent = r
                .spent_minor
                .filter(|s| *s > 0)
                .map(|s| (r.value as f64 * 100.0 / s as f64 * 1000.0).round() / 1000.0);
            r
        })
        .collect();
    // Sources that brought as much of the goal (nothing yet, most often) stand by how many
    // people they reached.
    let seen = |r: &SourceRow| r.reach.or(r.impressions).unwrap_or(0);
    out.sort_by(|a, b| {
        b.value
            .cmp(&a.value)
            .then(seen(b).cmp(&seen(a)))
            .then(a.source.cmp(&b.source))
    });
    out.truncate(MAX_SOURCES);
    (out, totals)
}

/// The leader among `rows`: the most of the goal per spend among paid sources that each
/// reached the sample, once at least two did.
pub fn leader(rows: &[SourceRow]) -> (Option<String>, Option<String>) {
    let paid: Vec<&SourceRow> = rows
        .iter()
        .filter(|r| r.value_per_100_spent.is_some())
        .collect();
    if paid.len() < 2 {
        return (None, Some("nothing_to_compare".into()));
    }
    let enough: Vec<&SourceRow> = paid.into_iter().filter(|r| r.enough).collect();
    if enough.len() < 2 {
        return (None, Some("small_sample".into()));
    }
    let best = enough
        .iter()
        .max_by(|a, b| {
            a.value_per_100_spent
                .partial_cmp(&b.value_per_100_spent)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|r| r.source.clone());
    (best, None)
}

/// Each account's followers as last counted.
async fn followers(repos: &mut dyn TenantRepos) -> Result<BTreeMap<Uuid, i64>, AppError> {
    Ok(repos
        .studio_posts()
        .latest_account_days()
        .await?
        .into_iter()
        .filter_map(|d| Some((d.capability_id.0, d.numbers.followers?)))
        .collect())
}

/// `at` as the day a person in Türkiye reads: 26.12.2026.
fn day_text(at: OffsetDateTime) -> String {
    let day = social::posts::local_day(chrono_tz::Europe::Istanbul, at);
    format!(
        "{:02}.{:02}.{}",
        day.day(),
        u8::from(day.month()),
        day.year()
    )
}

async fn compare_in(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    window_days: Option<u32>,
) -> Result<CompareOut, AppError> {
    if window_days.is_some_and(|n| !(7..=180).contains(&n)) {
        return Err(invalid("window_days", "7 to 180"));
    }
    let (g, _) = goal_of(repos).await?;
    let days = window_days.unwrap_or(g.window_days);
    let since = ctx.now - Duration::days(i64::from(days));
    let records = flow::arrived(
        repos,
        RESULTS,
        &[kind::RESULT, kind::SALE],
        since,
        MAX_FLOW_PAGE as usize,
    )
    .await?;
    let (mut sources, totals) = tally(&records, &g);
    reported(repos, &records, &mut sources).await?;
    named_posts(repos, &mut sources).await?;
    numbers::judge(&mut sources, &followers(repos).await?);
    let (leader, no_leader) = leader(&sources);
    let tz = social::posts::zone_or_default(&repos.studio_posts().posting_settings().await?.tz);
    let accounts = facts::growth(repos, social::posts::local_day(tz, ctx.now)).await?;
    Ok(CompareOut {
        goal: g.goal,
        min_sample: g.min_sample,
        window_days: days,
        since,
        formats: numbers::formats(&sources),
        accounts,
        sources,
        totals,
        leader,
        no_leader,
        records: records.len(),
    })
}

/// How many sources with a name the page lists now; none while the module is not installed.
pub(crate) async fn named_sources(
    repos: &mut dyn TenantRepos,
    now: OffsetDateTime,
) -> Result<u32, AppError> {
    let (g, _) = goal_of(repos).await?;
    let records = flow::arrived(
        repos,
        RESULTS,
        &[kind::RESULT, kind::SALE],
        now - Duration::days(i64::from(g.window_days)),
        MAX_FLOW_PAGE as usize,
    )
    .await?;
    let (rows, _) = tally(&records, &g);
    Ok(rows.iter().filter(|r| r.kind != "unknown").count() as u32)
}

/// Gives Jeeta's own posts among `rows` what a person knows them by: the first line of their
/// caption, their page, their day, their format and the account they went out on.
pub async fn named_posts(
    repos: &mut dyn TenantRepos,
    rows: &mut [SourceRow],
) -> Result<(), AppError> {
    let id_of = |r: &SourceRow| {
        let id = r.source.strip_prefix("post:")?;
        Uuid::parse_str(id).ok().map(PublicationId)
    };
    let own: Vec<_> = rows.iter().filter_map(id_of).collect();
    let found = repos.studio().get_publications(&own).await?;
    let mut found: BTreeMap<_, _> = found.into_iter().map(|p| (p.id, p)).collect();
    let posts: Vec<_> = rows
        .iter()
        .enumerate()
        .filter_map(|(i, r)| Some((i, found.remove(&id_of(r)?)?)))
        .collect();
    if posts.is_empty() {
        return Ok(());
    }
    // The words that went out, not the slot's own: a slot moves on to a new revision when it is
    // published, and that one has no piece.
    let ids: Vec<_> = posts.iter().map(|(_, p)| p.slot_id).collect();
    let (attempts, _) = repos.studio().slots_evidence(&ids).await?;
    let planned = repos.studio_posts().get_posts(&ids).await?;
    let channels: BTreeMap<_, _> = repos
        .capabilities()
        .list(CapabilityFilter::default())
        .await?
        .into_iter()
        .map(|c| (c.id, c.kind_key))
        .collect();
    for (i, p) in posts {
        let row = &mut rows[i];
        if let Some(a) = attempts.iter().find(|a| a.piece().id == p.piece_id) {
            let line = super::content::posts::first_line(&a.piece().text);
            if !line.is_empty() {
                row.label = line;
            }
        }
        row.url = p.url.as_ref().map(ToString::to_string);
        row.published_at = Some(p.published_at);
        row.post = Some(numbers::PostView {
            format: planned
                .iter()
                .find(|x| x.slot_id == p.slot_id)
                .map(|x| x.format.key().to_owned()),
            capability_id: p.capability_id.0,
            channel: channels.get(&p.capability_id).cloned().unwrap_or_default(),
            ..numbers::PostView::default()
        });
    }
    Ok(())
}

/// Marks on each ad's sales whether advertising reported them back to the platform
/// (`usecases::ads::conversions`): reported, or still waiting.
async fn reported(
    repos: &mut dyn TenantRepos,
    records: &[RecordOut],
    rows: &mut [SourceRow],
) -> Result<(), AppError> {
    for r in records.iter().filter(|r| r.kind == kind::SALE) {
        let (source, kind, _) = sale_source(r);
        if kind != "ad" {
            continue;
        }
        let Some(row) = rows.iter_mut().find(|x| x.source == source) else {
            continue;
        };
        let marks = repos.flow().receipts(r.id).await?;
        match marks
            .iter()
            .find(|m| m.consumer == crate::usecases::modules::ADS)
        {
            Some(m) if m.outcome == crate::ports::flow::ReceiptOutcome::Used => {
                row.sales_reported += 1;
            }
            Some(_) => {}
            None => row.sales_report_waiting += 1,
        }
    }
    Ok(())
}

/// The sources side by side over the window, measured by the workspace's goal.
pub async fn compare(deps: &Deps, ctx: &Ctx, input: CompareInput) -> Result<CompareOut, AppError> {
    ctx.require(Permission::FlowWork)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    compare_in(repos.as_mut(), ctx, input.window_days).await
}

/// What waits for the module.
#[derive(Clone, Debug, Serialize)]
pub struct PendingOut {
    /// Records that came in and no one here marked yet, by kind.
    pub waiting: BTreeMap<String, usize>,
    /// When the module last wrote what it learned.
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_insight_at: Option<OffsetDateTime>,
    pub goal: GoalOut,
}

/// What came in since the module's worker last marked it, and when it last learned something.
pub async fn pending(deps: &Deps, ctx: &Ctx) -> Result<PendingOut, AppError> {
    ctx.require(Permission::FlowWork)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let mut waiting = BTreeMap::new();
    for r in flow::waiting_for(repos.as_mut(), RESULTS, MAX_FLOW_PAGE).await? {
        *waiting.entry(r.kind).or_insert(0) += 1;
    }
    let last = flow::recent_from(
        repos.as_mut(),
        RESULTS,
        &[kind::LEARNING],
        OffsetDateTime::UNIX_EPOCH,
        1,
    )
    .await?;
    let (g, set) = goal_of(repos.as_mut()).await?;
    Ok(PendingOut {
        waiting,
        last_insight_at: last.first().map(|r| r.created_at),
        goal: goal_out(g, set),
    })
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InsightInput {
    /// What was learned, in a sentence: 10 to 500 characters.
    pub statement: String,
    /// The sources it is about, as [`compare`] names them: 1 to 5.
    pub sources: Vec<String>,
    /// Days compared: 7 to 180; the workspace's window when left out.
    #[serde(default)]
    pub window_days: Option<u32>,
    /// The caller's key for this insight: the same key answers the same insight.
    pub request_key: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct InsightOut {
    pub statement: String,
    pub goal: String,
    pub window_days: u32,
    /// The named sources as they stand now.
    pub sources: Vec<SourceRow>,
}

/// Writes what was learned about `sources` as a `learning` record, measured now. Refuses a
/// source the window does not hold (`unknown_source`) and one whose sample is below the
/// workspace's minimum (`small_sample`): a source is not called better on a few results.
pub async fn insight_write(
    deps: &Deps,
    ctx: &Ctx,
    input: InsightInput,
) -> Result<InsightOut, AppError> {
    ctx.require(Permission::FlowWork)?;
    let statement = input.statement.trim().to_owned();
    if !(10..=500).contains(&statement.chars().count()) {
        return Err(invalid("statement", "10 to 500 characters"));
    }
    if input.sources.is_empty() || input.sources.len() > 5 {
        return Err(invalid("sources", "1 to 5 sources"));
    }
    if !(1..=200).contains(&input.request_key.chars().count()) {
        return Err(invalid("request_key", "1 to 200 characters"));
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let c = compare_in(repos.as_mut(), ctx, input.window_days).await?;
    let mut named = Vec::new();
    for s in &input.sources {
        let Some(row) = c.sources.iter().find(|r| &r.source == s) else {
            return Err(refused(
                "unknown_source",
                "the window holds no such source",
                json!({ "source": s }),
            ));
        };
        if !row.enough {
            return Err(refused(
                "small_sample",
                "too few results to learn from this source yet",
                json!({ "source": s, "sample": row.sample, "min_sample": c.min_sample }),
            ));
        }
        if !named.iter().any(|r: &SourceRow| &r.source == s) {
            named.push(row.clone());
        }
    }
    let channel = match named[0].kind.as_str() {
        "ad" => "ads".to_owned(),
        "channel" => named[0].label.clone(),
        other => other.to_owned(),
    };
    flow::put_builtin(
        repos.as_mut(),
        ctx,
        RESULTS,
        kind::LEARNING,
        &format!("insight:{}", input.request_key),
        &statement,
        &format!("{} · {} days", c.goal, c.window_days),
        Some("/results".into()),
        json!({
            "channel": channel,
            "metrics": { "goal": c.goal, "window_days": c.window_days, "sources": named },
            "statement": statement,
            "sources": input.sources,
            "min_sample": c.min_sample,
        }),
        &[],
    )
    .await?;
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "results.insight.written",
            "workspace",
            ctx.workspace_id,
            json!({ "sources": input.sources, "goal": c.goal, "window_days": c.window_days }),
        )?)
        .await?;
    repos.commit().await?;
    Ok(InsightOut {
        statement,
        goal: c.goal,
        window_days: c.window_days,
        sources: named,
    })
}

//! The weekly account of the social media work (the owner, 26 December 2026: what an agency sends
//! its client). One email on Monday morning to the people who run the workspace: what went out
//! last week and how it did next to the week before, what goes out this week, how far ahead the
//! plan is filled, and only then what waits for them (a shoot, an account to sign in to again).
//!
//! It goes out through the platform's own account mailbox, so a workspace needs no mailbox of its
//! own; nothing where that mailbox is not configured. A workspace with neither a post nor a plan
//! gets none, and a person turns it off with the posting rules (`PostingPolicy::weekly_report`).
//!
//! `StudioControl::weekly_report` holds the Monday reported last. It is written before the first
//! email goes out and taken back only when no email can have gone out, so a crash or an unclear
//! answer never sends a week twice.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use jt_capability::{CapabilityId, StoredStatus};
use jt_connector::{ConnectorError, Provider};
use jt_studio::{
    IDEA_SHOOT_DAYS, IdeaStatus, Measurement, ShootReason, ShootStatus, SlotState,
    WeeklyReportMark, day_words, supported_formats,
};
use jt_tenancy::WorkspaceId;
use time::{Date, Duration, OffsetDateTime, Weekday};

use super::posts as post_rules;
use crate::error::AppError;
use crate::ports::connectors::{ACCOUNT_MAIL_SCOPE, MailMessage};
use crate::ports::studio::SlotQuery;
use crate::ports::{CapabilityFilter, TenantRepos};
use crate::usecases::content::posts::{first_line, platform_name};
use crate::usecases::inbox::notices::{SEND_TIMEOUT, recipients};
use crate::usecases::results::facts::{self, Week};
use crate::usecases::social::watch;
use crate::usecases::{Deps, modules, plural};

/// The local hour of Monday it goes out from.
const FROM_HOUR: i64 = 9;
/// How long after that it may still go out (the server was down, the mail server refused).
const LATE_FOR: Duration = Duration::hours(36);
/// The most attempts at one week's report.
const MAX_ATTEMPTS: u32 = 5;
/// How long the plan is looked at ahead.
const AHEAD: Duration = Duration::days(28);
/// The most lines of what has to be shot.
const MAX_SHOOTS: usize = 5;
/// What the `Message-ID` of every report starts with, before the workspace's id.
pub(crate) const ID_PREFIX: &str = "jeeta-weekly.";

/// One account a post went out on.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Reached {
    platform: &'static str,
    url: Option<String>,
    reach: Option<i64>,
    likes: Option<i64>,
    /// It is no longer on the account.
    removed: bool,
}

/// One post that went out, on each account it went out on.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Sent {
    day: Date,
    title: String,
    on: Vec<Reached>,
}

/// One planned day.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Ahead {
    day: Date,
    title: String,
}

/// What the report tells.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Report {
    monday: Date,
    last_week: Vec<Sent>,
    week_before: Vec<Sent>,
    /// The posts last week's plan held that did not go out: their time passed.
    missed: usize,
    /// What goes out from the report's Monday on, by day.
    ahead: Vec<Ahead>,
    /// What still has to be shot, by the last day it can come.
    shoots: Vec<(Option<Date>, String)>,
    /// The accounts that need a new sign-in.
    reconnect: Vec<String>,
    /// How each account did in the last week, by its name.
    accounts: Vec<(String, Week)>,
    /// The good files left to post, when they last less than [`FILES_WEEKS`]: how many, and the
    /// weeks they carry.
    files_low: Option<(usize, usize)>,
}

/// The weeks of posts the library is meant to carry.
const FILES_WEEKS: usize = 4;

/// Sends the report of the week before `now`'s Monday when it is due: `true` when it went out (or
/// may have).
pub async fn mail_week(d: &Deps, ws: WorkspaceId, now: OffsetDateTime) -> Result<bool, AppError> {
    if d.apps.account_mailbox().is_none() || d.connectors.mail_sender(Provider::Mail).is_none() {
        return Ok(false);
    }
    let mut r = d.uow.tenant(ws).await?;
    let settings = r.studio_posts().posting_settings().await?;
    let tz = post_rules::zone_or_default(&settings.tz);
    let monday = post_rules::monday(post_rules::local_day(tz, now));
    let from = post_rules::day_start(tz, monday) + Duration::hours(FROM_HOUR);
    if !settings.policy.weekly_report || now < from || now >= from + LATE_FOR {
        return Ok(false);
    }
    let due = |mark: Option<WeeklyReportMark>| match mark {
        Some(m) if m.monday == monday => !m.sent && m.attempts < MAX_ATTEMPTS,
        Some(m) => m.monday < monday,
        None => true,
    };
    if !due(r.studio_control().read_control().await?.weekly_report) {
        return Ok(false);
    }
    let registry = r.workspace().module_registry().await?;
    if !modules::installed_in(registry.as_ref(), modules::SOCIAL)? {
        return Ok(false);
    }
    let report = read(r.as_mut(), tz, monday).await?;
    let to = recipients(r.as_mut()).await?;
    if report.is_empty() || to.is_empty() {
        return Ok(false);
    }
    let business = r.workspace().get().await?.name;
    // Claimed: from here the week counts as reported.
    let mark = r.studio_control().lock_control().await?.weekly_report;
    if !due(mark) {
        return Ok(false);
    }
    let claimed = WeeklyReportMark {
        monday,
        attempts: mark
            .filter(|m| m.monday == monday)
            .map_or(1, |m| m.attempts + 1),
        sent: true,
    };
    r.studio_control().set_weekly_report(claimed).await?;
    r.commit().await?;

    let base = d
        .apps
        .public_base_url()
        .map(|u| u.as_str().trim_end_matches('/').to_owned());
    let (subject, text) = words(&report, &business, base.as_deref());
    let reached = mail_all(d, ws, to, (&subject, &text), &monday.to_string()).await;
    if !reached {
        let mut r = d.uow.tenant(ws).await?;
        if r.studio_control().lock_control().await?.weekly_report == Some(claimed) {
            r.studio_control()
                .set_weekly_report(WeeklyReportMark {
                    sent: false,
                    ..claimed
                })
                .await?;
            r.commit().await?;
        }
    }
    Ok(reached)
}

/// Tells the people who run the workspace of a post that is out and should not stay as it is
/// (`social.post_check` on a published post): what was found, and the post's own address, since
/// only they can take it down or change it there. `slot`: one email to each of them per post.
/// `true` when it went out (or may have); not at all while the weekly report is turned off.
pub(crate) async fn mail_published_problem(
    d: &Deps,
    ws: WorkspaceId,
    slot: jt_studio::SlotId,
    platform: &str,
    url: Option<&url::Url>,
    note: &str,
) -> Result<bool, AppError> {
    let mut text = format!(
        "The {platform} post was looked at again after it went out. What was found:\n\n{note}\n"
    );
    if let Some(url) = url {
        let _ = write!(text, "\nPost: {url}\n");
    }
    text.push_str("\nYou can correct or remove the post on the platform itself.");
    let about = format!("post.{slot}");
    mail_about_post(d, ws, "a live post needs your attention", &text, &about).await
}

/// Tells the same people that a post planned for `at` came off the plan when it was looked at
/// before going out (`social.post_check`), and why: no content stands behind it to be made again.
pub(crate) async fn mail_post_taken_back(
    d: &Deps,
    ws: WorkspaceId,
    slot: jt_studio::SlotId,
    platform: &str,
    at: OffsetDateTime,
    note: &str,
) -> Result<bool, AppError> {
    let tz = {
        let mut r = d.uow.tenant(ws).await?;
        post_rules::zone_or_default(&r.studio_posts().posting_settings().await?.tz)
    };
    let day = long_day(post_rules::local_day(tz, at));
    let text = format!(
        "The {platform} post planned for {day} was looked at before it went out, and it does not go out. What was found:\n\n{note}\n\nThe rest of the plan stays as it is. The post can be planned again once this is put right."
    );
    let about = format!("taken.{slot}");
    mail_about_post(d, ws, "a planned post was taken back", &text, &about).await
}

/// Tells the same people that a post Jeeta published is no longer on its account
/// (`social::watch`): they may have taken it down, or the platform did.
pub(crate) async fn mail_published_removed(
    d: &Deps,
    ws: WorkspaceId,
    slot: jt_studio::SlotId,
    platform: &str,
    published_at: OffsetDateTime,
    title: &str,
) -> Result<bool, AppError> {
    let tz = {
        let mut r = d.uow.tenant(ws).await?;
        post_rules::zone_or_default(&r.studio_posts().posting_settings().await?.tz)
    };
    let day = long_day(post_rules::local_day(tz, published_at));
    let mut text = format!("The {platform} post published on {day} is no longer on the account.\n");
    if !title.is_empty() {
        let _ = write!(text, "\n“{title}”\n");
    }
    let _ = write!(
        text,
        "\nIf you removed it, there is nothing to do. If you did not, look at the notifications in the {platform} app: the platform may have removed it."
    );
    let about = format!("removed.{slot}");
    mail_about_post(d, ws, "a post is no longer live", &text, &about).await
}

pub(crate) async fn mail_about_post(
    d: &Deps,
    ws: WorkspaceId,
    what: &str,
    text: &str,
    about: &str,
) -> Result<bool, AppError> {
    let (to, business) = {
        let mut r = d.uow.tenant(ws).await?;
        let settings = r.studio_posts().posting_settings().await?;
        if !settings.policy.weekly_report {
            return Ok(false);
        }
        (
            recipients(r.as_mut()).await?,
            r.workspace().get().await?.name,
        )
    };
    let subject = format!("{business}: {what}");
    Ok(mail_all(d, ws, to, (&subject, text), about).await)
}

/// One email of `subject` and `text` to each of `to` from the platform's account mailbox, its
/// `Message-ID` naming `about`: `true` when one went out, or may have.
pub(crate) async fn mail_all(
    d: &Deps,
    ws: WorkspaceId,
    to: Vec<String>,
    (subject, text): (&str, &str),
    about: &str,
) -> bool {
    let (Some(mailbox), Some(sender)) = (
        d.apps.account_mailbox(),
        d.connectors.mail_sender(Provider::Mail),
    ) else {
        return false;
    };
    if let Err(e) = d.hosts.allow(ACCOUNT_MAIL_SCOPE, &mailbox.egress_host()) {
        warn(ws, e.code.as_str());
        return false;
    }
    let domain = mailbox
        .from_address
        .rsplit_once('@')
        .map_or("jeeta.invalid", |(_, d)| d);
    let mut reached = false;
    for (n, address) in to.into_iter().enumerate() {
        let mail = MailMessage {
            to: address,
            cc: Vec::new(),
            bcc: Vec::new(),
            subject: subject.to_owned(),
            text: text.to_owned(),
            message_id: format!("<{ID_PREFIX}{ws}.{about}.{n}@{domain}>"),
            in_reply_to: None,
            references: Vec::new(),
            attachments: Vec::new(),
            from_name: Some(mailbox.from_name.clone()),
            list_unsubscribe: None,
            attachment_files: Vec::new(),
            auto_submitted: true,
            notice_marker: None,
        };
        let credential = mailbox.credential();
        let sending = sender.send(ACCOUNT_MAIL_SCOPE, &credential, mail);
        match tokio::time::timeout(SEND_TIMEOUT, sending).await {
            Ok(Ok(_)) | Ok(Err(ConnectorError::Unknown { .. })) | Err(_) => reached = true,
            Ok(Err(_)) => warn(ws, "send_failed"),
        }
    }
    reached
}

fn warn(ws: WorkspaceId, code: &str) {
    tracing::warn!(workspace_id = %ws, code, "an email about the social media work failed");
}

/// The first counter of `keys` the platform gave for the post.
fn counter(m: Option<&Measurement>, keys: &[&str]) -> Option<i64> {
    let raw = &m?.raw_metrics;
    keys.iter().find_map(|k| raw.get(*k).copied().flatten())
}

async fn read(
    r: &mut dyn TenantRepos,
    tz: chrono_tz::Tz,
    monday: Date,
) -> Result<Report, AppError> {
    let start = |day: Date| post_rules::day_start(tz, day);
    let accounts: BTreeMap<CapabilityId, _> = r
        .capabilities()
        .list(CapabilityFilter::default())
        .await?
        .into_iter()
        .filter(|c| !supported_formats(&c.kind_key).is_empty())
        .map(|c| (c.id, c))
        .collect();
    let platform = |id: &CapabilityId| platform_name(accounts.get(id).map_or("", |c| &c.kind_key));

    // What went out in the last two weeks, with its newest numbers.
    let (from, until) = (start(monday - Duration::days(14)), start(monday));
    let mut published: Vec<_> = r
        .studio()
        .publications_between(from, until)
        .await?
        .into_iter()
        .filter(|p| accounts.contains_key(&p.capability_id))
        .collect();
    published.sort_by_key(|p| (p.published_at, p.slot_id));
    let slots: Vec<_> = published.iter().map(|p| p.slot_id).collect();
    let changes = watch::changes(r).await?;
    let (attempts, measurements) = r.studio().slots_evidence(&slots).await?;
    let (mut last_week, mut week_before): (Vec<Sent>, Vec<Sent>) = Default::default();
    for p in &published {
        let day = post_rules::local_day(tz, p.published_at);
        let title = attempts
            .iter()
            .find(|a| a.piece().id == p.piece_id)
            .map(|a| first_line(&a.piece().text))
            .unwrap_or_default();
        let numbers = measurements
            .iter()
            .filter(|m| m.publication_id == Some(p.id) && !m.raw_metrics.is_empty())
            .max_by_key(|m| m.measured_at);
        let on = Reached {
            platform: platform(&p.capability_id),
            url: p.url.as_ref().map(ToString::to_string),
            reach: counter(numbers, &["reach", "impressions"]),
            likes: counter(
                numbers,
                &["likes", "like_count", "post_reactions_like_total"],
            ),
            removed: changes.get(&p.slot_id) == Some(&watch::Change::Removed),
        };
        let week = if day >= monday - Duration::days(7) {
            &mut last_week
        } else {
            &mut week_before
        };
        // The same words on the same day are one post on several accounts.
        match week
            .iter_mut()
            .find(|s| !title.is_empty() && s.day == day && s.title == title)
        {
            Some(s) => s.on.push(on),
            None => week.push(Sent {
                day,
                title,
                on: vec![on],
            }),
        }
    }

    // What last week's plan held and did not go out, whoever's fault it was; a post a person took
    // off the plan was no longer in it.
    let out: BTreeSet<_> = published.iter().map(|p| p.slot_id).collect();
    let missed = r
        .studio_posts()
        .posts_from(until - Duration::days(7))
        .await?
        .into_iter()
        .filter(|p| {
            p.retired
                .as_ref()
                .is_some_and(|x| x.reason == jt_studio::RetirementReason::MissedGrace)
                && p.publish_at < until
                && !out.contains(&p.slot_id)
        })
        .count();

    // What is planned: the scheduled posts, then the ideas on days nothing is scheduled for yet.
    let planned: BTreeMap<_, _> = r
        .studio()
        .list_slots(SlotQuery {
            from: until,
            until: until + AHEAD,
            hypothesis_id: None,
            lane: None,
        })
        .await?
        .into_iter()
        .filter(|s| matches!(s.state, SlotState::Planned | SlotState::Ready))
        .map(|s| (s.id, s.revision))
        .collect();
    let ids: Vec<_> = planned.keys().copied().collect();
    let mut posts = r.studio_posts().get_posts(&ids).await?;
    posts.retain(|p| p.retired.is_none());
    posts.sort_by_key(|p| (p.publish_at, p.slot_id));
    let wanted: Vec<_> = posts
        .iter()
        .map(|p| (p.slot_id, planned[&p.slot_id]))
        .collect();
    let pieces: BTreeMap<_, _> = r.studio().get_pieces(&wanted).await?.into_iter().collect();
    let ideas = r.ideas().list_ideas().await?;
    let mut ahead = BTreeSet::new();
    let mut held = BTreeSet::new();
    for p in &posts {
        let day = post_rules::local_day(tz, p.publish_at);
        held.insert(day);
        let title = pieces
            .get(&p.slot_id)
            .map(|piece| first_line(&piece.text))
            .filter(|t| !t.is_empty())
            .or_else(|| {
                ideas
                    .iter()
                    .find(|i| i.day == Some(day))
                    .map(|i| i.title.clone())
            })
            .unwrap_or_else(|| platform(&p.capability_id).to_owned());
        ahead.insert(Ahead { day, title });
    }
    for i in &ideas {
        if let Some(day) = i.day
            && day >= monday
            && day < monday + AHEAD
            && !held.contains(&day)
            && (i.is_open() || i.status == IdeaStatus::InProduction)
        {
            ahead.insert(Ahead {
                day,
                title: i.title.clone(),
            });
        }
    }

    // The files left to post, against what the rhythm uses up.
    let a_week = usize::from(
        r.studio_posts()
            .posting_settings()
            .await?
            .policy
            .post_days_per_week,
    );
    let left = super::outlook::fresh_files(r, &ideas, until).await?.len();
    let files_low = (left < FILES_WEEKS * a_week).then(|| (left, left / a_week.max(1)));

    // What waits for the people of the workspace.
    let mut shoots = Vec::new();
    for q in r.studio_materials().list_shoot_requests().await? {
        if q.status != ShootStatus::Open {
            continue;
        }
        let idea = match &q.reason {
            ShootReason::Idea { idea_id } => ideas.iter().find(|i| i.id == *idea_id),
            _ => None,
        };
        // Put aside meanwhile: nobody should film for it.
        if idea.is_some_and(|i| matches!(i.status, IdeaStatus::Parked | IdeaStatus::Rejected)) {
            continue;
        }
        let last = idea
            .and_then(|i| i.day)
            .map(|day| day - Duration::days(IDEA_SHOOT_DAYS));
        // Its day has passed: the plan gives it a new one.
        if last.is_some_and(|day| day < monday) {
            continue;
        }
        shoots.push((last, first_line(&q.text)));
    }
    shoots.sort_by_key(|(last, _)| (last.is_none(), *last));
    let mut reconnect: Vec<String> = accounts
        .values()
        .filter(|c| {
            c.status != StoredStatus::Retired && c.connector_public["reconnect_required"] == true
        })
        .map(|c| match c.name.trim() {
            "" => platform_name(&c.kind_key).to_owned(),
            name => format!("{} ({name})", platform_name(&c.kind_key)),
        })
        .collect();
    reconnect.sort();
    let last_monday = (monday - Duration::days(7)).to_string();
    let accounts = facts::growth(r, monday - Duration::days(1))
        .await?
        .into_iter()
        .filter_map(|g| {
            let week = g.weeks.into_iter().find(|w| w.from == last_monday)?;
            Some((platform_name(&g.channel).to_owned(), week))
        })
        .collect();
    Ok(Report {
        accounts,
        monday,
        last_week,
        week_before,
        ahead: ahead.into_iter().collect(),
        shoots,
        reconnect,
        files_low,
        missed,
    })
}

impl Report {
    /// Nothing went out for two weeks and nothing is planned: there is nothing to account for.
    fn is_empty(&self) -> bool {
        self.last_week.is_empty() && self.week_before.is_empty() && self.ahead.is_empty()
    }
}

/// `day` as "25 December, Friday".
pub(crate) fn long_day(day: Date) -> String {
    let weekday = match day.weekday() {
        Weekday::Monday => "Monday",
        Weekday::Tuesday => "Tuesday",
        Weekday::Wednesday => "Wednesday",
        Weekday::Thursday => "Thursday",
        Weekday::Friday => "Friday",
        Weekday::Saturday => "Saturday",
        Weekday::Sunday => "Sunday",
    };
    format!("{}, {weekday}", day_words(day))
}

/// "2 posts, reached 105 people, 11 likes": only the numbers the platforms gave.
fn total(week: &[Sent]) -> String {
    if week.is_empty() {
        return "no posts".to_owned();
    }
    let sum = |of: fn(&Reached) -> Option<i64>| {
        week.iter()
            .flat_map(|s| &s.on)
            .filter_map(of)
            .reduce(|a, b| a.saturating_add(b))
    };
    let mut out = plural(week.len(), "post");
    if let Some(n) = sum(|r| r.reach) {
        let _ = write!(out, ", reached {n} people");
    }
    if let Some(n) = sum(|r| r.likes) {
        let _ = write!(out, ", {}", plural(n, "like"));
    }
    out
}

/// "72 followers (up 4), 31 profile visits, 9 link clicks": only what the platform
/// counted; `None` when it counted nothing.
fn account_words(w: &Week) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(n) = w.followers {
        parts.push(match w.gained {
            Some(g) if g > 0 => format!("{} (up {g})", plural(n, "follower")),
            Some(g) if g < 0 => format!("{} (down {})", plural(n, "follower"), -g),
            Some(_) => format!("{} (unchanged)", plural(n, "follower")),
            None => plural(n, "follower"),
        });
    }
    if let Some(n) = w.profile_visits {
        parts.push(plural(n, "profile visit"));
    }
    if let Some(n) = w.link_clicks {
        parts.push(plural(n, "link click"));
    }
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// The email's subject and its text.
fn words(report: &Report, business: &str, base: Option<&str>) -> (String, String) {
    let subject = format!("{business}: last week, {}", total(&report.last_week));
    let mut t = format!(
        "LAST WEEK ({} - {})\n{}.\nThe week before: {}.\n",
        day_words(report.monday - Duration::days(7)),
        day_words(report.monday - Duration::days(1)),
        total(&report.last_week),
        total(&report.week_before),
    );
    if report.missed > 0 {
        let _ = writeln!(
            t,
            "{} of the {} posts planned did not go out in time.",
            report.missed,
            report.last_week.len() + report.missed
        );
    }
    for s in &report.last_week {
        let _ = write!(t, "\n{}", long_day(s.day));
        if !s.title.is_empty() {
            let _ = write!(t, ": “{}”", s.title);
        }
        t.push('\n');
        for on in &s.on {
            let mut parts = Vec::new();
            if let Some(n) = on.reach {
                parts.push(format!("reached {n} people"));
            }
            if let Some(n) = on.likes {
                parts.push(plural(n, "like"));
            }
            if on.removed {
                parts.push("later taken down".to_owned());
            }
            if parts.is_empty() {
                parts.push("live, no numbers yet".to_owned());
            }
            let _ = write!(t, "  {}: {}", on.platform, parts.join(", "));
            if let Some(url) = on.url.as_ref().filter(|_| !on.removed) {
                let _ = write!(t, "\n  {url}");
            }
            t.push('\n');
        }
    }

    let accounts: Vec<String> = report
        .accounts
        .iter()
        .filter_map(|(name, week)| Some(format!("{name}: {}\n", account_words(week)?)))
        .collect();
    if !accounts.is_empty() {
        let _ = write!(t, "\nACCOUNTS\n{}", accounts.concat());
    }

    t.push_str("\nTHIS WEEK\n");
    let next = report.monday + Duration::days(7);
    let this_week: Vec<_> = report.ahead.iter().filter(|a| a.day < next).collect();
    if this_week.is_empty() {
        t.push_str("No posts planned.\n");
    }
    for a in this_week {
        let _ = writeln!(t, "{}: “{}”", long_day(a.day), a.title);
    }
    let later: BTreeSet<_> = report
        .ahead
        .iter()
        .filter(|a| a.day >= next)
        .map(|a| a.day)
        .collect();
    if let Some(last) = later.last() {
        let _ = writeln!(
            t,
            "After that, {} planned, the last on {}.",
            plural(later.len(), "more posting day"),
            day_words(*last)
        );
    }
    if let Some(base) = base {
        let _ = writeln!(t, "Calendar: {base}/social");
    }

    if !report.shoots.is_empty() || !report.reconnect.is_empty() || report.files_low.is_some() {
        t.push_str("\nWAITING FOR YOU\n");
        for name in &report.reconnect {
            let _ = write!(t, "Sign in to {name} again");
            match base {
                Some(base) => {
                    let _ = writeln!(t, ": {base}/connect");
                }
                None => t.push_str(".\n"),
            }
        }
        if let Some(low) = report.files_low {
            t.push_str(&match low {
                (0, _) => "No new photos or videos left to post".to_owned(),
                (n, 0) => format!(
                    "{} left to post, not enough for a week",
                    plural(n, "new file")
                ),
                (n, w) => {
                    format!(
                        "{} left to post, enough for about {}",
                        plural(n, "new file"),
                        plural(w, "week")
                    )
                }
            });
            match base {
                Some(base) => {
                    let _ = writeln!(t, ". Add new ones: {base}/materials");
                }
                None => t.push_str(".\n"),
            }
        }
        for (last, text) in report.shoots.iter().take(MAX_SHOOTS) {
            match last {
                Some(day) => {
                    let _ = writeln!(t, "To film by {}: {text}", day_words(*day));
                }
                None => {
                    let _ = writeln!(t, "To film: {text}");
                }
            }
        }
        if report.shoots.len() > MAX_SHOOTS {
            let _ = writeln!(t, "{} more to film.", report.shoots.len() - MAX_SHOOTS);
        }
    }
    t.push_str("\nYou can turn this email off in Social media → Settings → Posting rules.");
    (subject, t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    fn on(platform: &'static str, reach: Option<i64>, likes: Option<i64>) -> Reached {
        Reached {
            platform,
            url: Some(format!("https://example.com/{platform}")),
            reach,
            likes,
            removed: false,
        }
    }

    #[test]
    fn the_report_reads_as_an_account_of_the_week() {
        let report = Report {
            monday: date!(2026 - 12 - 28),
            last_week: vec![Sent {
                day: date!(2026 - 12 - 25),
                title: "Masanın en tatlı köşesi".into(),
                on: vec![
                    on("Instagram", Some(35), Some(3)),
                    on("Facebook", None, None),
                ],
            }],
            week_before: Vec::new(),
            missed: 1,
            ahead: vec![
                Ahead {
                    day: date!(2026 - 12 - 30),
                    title: "2027'de masanda kim dursun?".into(),
                },
                Ahead {
                    day: date!(2027 - 01 - 05),
                    title: "Boyama".into(),
                },
            ],
            shoots: vec![(Some(date!(2027 - 01 - 02)), "Boyama videosu çek".into())],
            reconnect: vec!["Facebook (Dükkân)".into()],
            accounts: vec![
                (
                    "Instagram".into(),
                    Week {
                        followers: Some(72),
                        gained: Some(4),
                        profile_visits: Some(31),
                        ..Week::default()
                    },
                ),
                ("Facebook".into(), Week::default()),
            ],
            files_low: Some((7, 2)),
        };
        let (subject, text) = words(&report, "Dükkân", Some("https://jeeta.example"));
        assert_eq!(
            subject,
            "Dükkân: last week, 1 post, reached 35 people, 3 likes"
        );
        assert_eq!(
            text,
            "LAST WEEK (21 December - 27 December)\n\
             1 post, reached 35 people, 3 likes.\n\
             The week before: no posts.\n\
             1 of the 2 posts planned did not go out in time.\n\
             \n\
             25 December, Friday: “Masanın en tatlı köşesi”\n\
             \u{20}\u{20}Instagram: reached 35 people, 3 likes\n\
             \u{20}\u{20}https://example.com/Instagram\n\
             \u{20}\u{20}Facebook: live, no numbers yet\n\
             \u{20}\u{20}https://example.com/Facebook\n\
             \n\
             ACCOUNTS\n\
             Instagram: 72 followers (up 4), 31 profile visits\n\
             \n\
             THIS WEEK\n\
             30 December, Wednesday: “2027'de masanda kim dursun?”\n\
             After that, 1 more posting day planned, the last on 5 January.\n\
             Calendar: https://jeeta.example/social\n\
             \n\
             WAITING FOR YOU\n\
             Sign in to Facebook (Dükkân) again: https://jeeta.example/connect\n\
             7 new files left to post, enough for about 2 weeks. Add new ones: https://jeeta.example/materials\n\
             To film by 2 January: Boyama videosu çek\n\
             \n\
             You can turn this email off in Social media → Settings → Posting rules."
        );
    }
}

//! What the module mails to the people who run the workspace: a report once it is written, and at
//! most one email a day about what the look of the day found ([`super::watch`]). Both go out
//! through the platform's own mailbox, like the weekly account of the posts, and stop with it
//! (`PostingPolicy::weekly_report`).
//!
//! What is mailed is marked before it goes out and unmarked only when nothing can have gone out,
//! so nothing is sent twice.
use std::fmt::Write as _;

use jt_studio::day_words;
use jt_tenancy::WorkspaceId;
use serde_json::Value;
use time::{Date, Duration, OffsetDateTime};

use super::facts::{Facts, Sums};
use super::{reviews, share};
use crate::error::AppError;
use crate::ports::results::{NoticeRow, ReviewRow};
use crate::usecases::Deps;
use crate::usecases::ads::report::AdSums;
use crate::usecases::inbox::notices::recipients;
use crate::usecases::social::{posts as post_rules, weekly_report::mail_all};

/// The local hours an email may go out in.
const FROM_HOUR: i64 = 8;
const TO_HOUR: i64 = 21;
/// How long after it was written a report may still go out.
const LATE_FOR: Duration = Duration::hours(36);
/// The least time between two emails about notices: one a day, at about the same hour or earlier.
const NOTICES_EVERY: Duration = Duration::hours(20);
/// The notices that do not wait for it.
const URGENT: &[&str] = &["account_reconnect", "data_request_due"];

/// `from` to `to` as a person reads it: "1 December - 31 December 2026".
pub(crate) fn span(from: Date, to: Date) -> String {
    if from.year() == to.year() {
        format!("{} - {} {}", day_words(from), day_words(to), to.year())
    } else {
        format!(
            "{} {} - {} {}",
            day_words(from),
            from.year(),
            day_words(to),
            to.year()
        )
    }
}

/// Mails what waits for it. Answers how many emails' worth went out.
pub(crate) async fn run(d: &Deps, ws: WorkspaceId, now: OffsetDateTime) -> Result<u64, AppError> {
    let mut r = d.uow.tenant(ws).await?;
    let settings = r.studio_posts().posting_settings().await?;
    let tz = post_rules::zone_or_default(&settings.tz);
    let start = post_rules::day_start(tz, post_rules::local_day(tz, now));
    if !settings.policy.weekly_report
        || d.apps.account_mailbox().is_none()
        || now < start + Duration::hours(FROM_HOUR)
        || now >= start + Duration::hours(TO_HOUR)
    {
        return Ok(0);
    }
    let to = recipients(r.as_mut()).await?;
    if to.is_empty() {
        return Ok(0);
    }
    let business = r.workspace().get().await?.business();
    let reports: Vec<ReviewRow> = r
        .results()
        .reviews(20)
        .await?
        .into_iter()
        .filter(|x| {
            x.mailed_at.is_none()
                && now - x.written_at < LATE_FOR
                && reviews::kind(&x.kind).is_some_and(|k| k.report)
        })
        .collect();
    let notices = r.results().notices(now - super::watch::STANDS).await?;
    drop(r);
    let base = d
        .apps
        .public_base_url()
        .map(|u| u.as_str().trim_end_matches('/').to_owned());

    let mut sent = 0;
    for mut row in reports {
        row.mailed_at = Some(now);
        // The report opens without signing in, for as long as someone leaves its link open.
        row.link.get_or_insert_with(|| d.ids.uuid());
        save(d, ws, &row).await?;
        let page = match &base {
            Some(base) => Some(format!("{base}{}", share::path(d, ws, &row)?)),
            None => None,
        };
        let (subject, text) = report_words(&row, &business, page.as_deref(), base.as_deref());
        let about = format!("review.{}", row.id);
        if mail_all(d, ws, to.clone(), (&subject, &text), &about).await {
            sent += 1;
        } else {
            row.mailed_at = None;
            save(d, ws, &row).await?;
        }
    }

    let last = notices.iter().filter_map(|n| n.mailed_at).max();
    let new: Vec<NoticeRow> = notices
        .into_iter()
        .filter(|n| n.mailed_at.is_none() && n.cleared_at.is_none() && n.data["told"] != true)
        .collect();
    // A connection that stopped and a legal deadline are told the same day, whatever went out.
    let urgent = new.iter().any(|n| URGENT.contains(&n.kind.as_str()));
    if new.is_empty() || (!urgent && last.is_some_and(|at| now - at < NOTICES_EVERY)) {
        return Ok(sent);
    }
    let mark = async |at: Option<OffsetDateTime>| -> Result<(), AppError> {
        let mut r = d.uow.tenant(ws).await?;
        for n in &new {
            r.results()
                .save_notice(&NoticeRow {
                    mailed_at: at,
                    ..n.clone()
                })
                .await?;
        }
        r.commit().await
    };
    mark(Some(now)).await?;
    let (subject, text) = notice_words(&new, &business, base.as_deref());
    let about = format!("notices.{}", now.unix_timestamp());
    if mail_all(d, ws, to, (&subject, &text), &about).await {
        sent += 1;
    } else {
        mark(None).await?;
    }
    Ok(sent)
}

async fn save(d: &Deps, ws: WorkspaceId, row: &ReviewRow) -> Result<(), AppError> {
    let mut r = d.uow.tenant(ws).await?;
    r.results().save_review(row).await?;
    r.commit().await
}

/// 1250 as "1,250".
fn count(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// Minor units as "1,250 TRY".
fn money(minor: i64, currency: Option<&str>) -> String {
    format!("{} {}", count(minor / 100), currency.unwrap_or("TRY"))
}

/// The period's numbers beside those before it, one line each; only what was counted.
/// The week's advertising as the email's lines.
fn ad_sums(now: &AdSums, before: &AdSums, currency: &str) -> String {
    let mut t = String::new();
    let mut line = |name: &str, of: fn(&AdSums, &str) -> Option<String>| {
        if let Some(is) = of(now, currency) {
            let was = of(before, currency).unwrap_or_else(|| "none".to_owned());
            let _ = writeln!(t, "{name}: {is} (previous period: {was})");
        }
    };
    line("Spent", |s, c| Some(money(s.spent_minor, Some(c))));
    line("With tax", |s, c| s.paid_minor.map(|n| money(n, Some(c))));
    line("Impressions", |s, _| s.impressions.map(count));
    line("Clicks", |s, _| s.clicks.map(count));
    line("Results", |s, _| s.results.map(count));
    line("Cost per result", |s, c| {
        s.cost_per_result_minor.map(|n| money(n, Some(c)))
    });
    t
}

fn sums(now: &Sums, before: &Sums) -> String {
    let mut t = String::new();
    let mut line = |name: &str, is: Option<String>, was: Option<String>| {
        if let Some(is) = is {
            let was = was.unwrap_or_else(|| "unknown".to_owned());
            let _ = writeln!(t, "{name}: {is} (previous period: {was})");
        }
    };
    line(
        "Posts",
        Some(now.posts.to_string()),
        Some(before.posts.to_string()),
    );
    if now.stories + before.stories > 0 {
        line(
            "Stories",
            Some(now.stories.to_string()),
            Some(before.stories.to_string()),
        );
    }
    line("Reach", now.reach.map(count), before.reach.map(count));
    line(
        "Engagement",
        now.engagements.map(count),
        before.engagements.map(count),
    );
    line(
        "Followers",
        now.followers.map(count),
        before.followers.map(count),
    );
    line(
        "Profile visits",
        now.profile_visits.map(count),
        before.profile_visits.map(count),
    );
    line(
        "Link clicks",
        now.link_clicks.map(count),
        before.link_clicks.map(count),
    );
    if !now.site.is_empty() || !before.site.is_empty() {
        let of = |s: &Sums| {
            let visits = s.site.values().map(|c| c.visits).sum();
            let carts = s.site.values().map(|c| c.carts).sum();
            format!("{} visits, {} carts", count(visits), count(carts))
        };
        line("Site", Some(of(now)), Some(of(before)));
    }
    if now.sales + before.sales > 0 {
        let of = |s: &Sums| {
            format!(
                "{}, {}",
                s.sales,
                money(s.revenue_minor, s.currency.as_deref())
            )
        };
        line("Sales", Some(of(now)), Some(of(before)));
    }
    if now.spent_minor + before.spent_minor > 0 {
        let of = |s: &Sums| money(s.spent_minor, s.currency.as_deref());
        line("Ad spend", Some(of(now)), Some(of(before)));
    }
    t
}

/// A report's email: its summary, its numbers and the sections a busy person needs; the whole is
/// one tap away.
fn report_words(
    row: &ReviewRow,
    business: &str,
    page: Option<&str>,
    base: Option<&str>,
) -> (String, String) {
    let kind = reviews::kind(&row.kind);
    let name = kind.map_or("Report", |k| k.name);
    let subject = format!(
        "{business}: {}, {}",
        name.to_lowercase(),
        span(row.from, row.to)
    );
    let mut t = String::new();
    if let Some(summary) = row.words["summary"].as_str() {
        let _ = writeln!(t, "{summary}");
    }
    if row.kind == reviews::ADS_WEEK {
        let of =
            |k: &str| serde_json::from_value::<AdSums>(row.facts[k].clone()).unwrap_or_default();
        let currency = row.facts["currency"].as_str().unwrap_or("TRY");
        let _ = write!(
            t,
            "\nNUMBERS\n{}",
            ad_sums(&of("now"), &of("before"), currency)
        );
    } else if let Ok(facts) = serde_json::from_value::<Facts>(row.facts.clone()) {
        let _ = write!(t, "\nNUMBERS\n{}", sums(&facts.now, &facts.before));
    }
    let heading = |key: &str| {
        kind.and_then(|k| k.sections.iter().find(|s| s.key == key))
            .map(|s| s.title.to_uppercase())
    };
    for (key, beside) in [
        ("goals", "now"),
        ("decisions", "because"),
        ("questions", ""),
    ] {
        let rows = row.words[key].as_array().map_or(&[][..], Vec::as_slice);
        let (Some(title), false) = (heading(key), rows.is_empty()) else {
            continue;
        };
        let _ = writeln!(t, "\n{title}");
        for (i, x) in rows.iter().enumerate() {
            let _ = write!(t, "{}. {}", i + 1, x["text"].as_str().unwrap_or_default());
            if let Some(more) = x[beside].as_str() {
                let _ = write!(t, ": {more}");
            }
            t.push('\n');
        }
    }
    if let Some(page) = page {
        let _ = write!(t, "\nThe whole report: {page}\n");
    }
    if let Some(base) = base {
        let _ = writeln!(t, "To answer it: {base}/results?rapor={}", row.id);
    }
    (subject, t.trim_end().to_owned())
}

/// The email about what the look of the day found.
fn notice_words(notices: &[NoticeRow], business: &str, base: Option<&str>) -> (String, String) {
    let lines: Vec<String> = notices.iter().filter_map(notice_line).collect();
    let subject = match lines.as_slice() {
        [one] => format!("{business}: {}", one.split(". ").next().unwrap_or(one)),
        more => format!("{business}: {} things to know", more.len()),
    };
    let mut t = lines.join("\n\n");
    if let Some(base) = base {
        const SETUP: &[&str] = &[
            "setup_late",
            "one_manager",
            "access_review",
            "data_request_due",
            "keep_past",
        ];
        let page = if notices.iter().all(|n| SETUP.contains(&n.kind.as_str())) {
            "setup"
        } else {
            "results"
        };
        let _ = write!(t, "\n\nDetails: {base}/{page}");
    }
    (subject.trim_end_matches('.').to_owned(), t)
}

fn notice_line(n: &NoticeRow) -> Option<String> {
    let v = &n.data;
    let text = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
    let number = |k: &str| count(v[k].as_i64().unwrap_or_default());
    let day = |k: &str| {
        Date::parse(
            &text(k),
            time::macros::format_description!("[year]-[month]-[day]"),
        )
        .map_or_else(|_| text(k), day_words)
    };
    let post = |v: &Value| {
        let title = v["title"].as_str().unwrap_or_default();
        let url = v["url"].as_str().map_or(String::new(), |u| format!(" {u}"));
        if title.is_empty() {
            format!("A post{url}")
        } else {
            format!("“{title}”{url}")
        }
    };
    Some(match n.kind.as_str() {
        "account_reconnect" => format!(
            "You need to sign in to {} again. Until then no messages or numbers come from this account and nothing is posted to it.",
            text("account")
        ),
        "account_unread" => format!(
            "The numbers of {} have not come in since {}.",
            text("account"),
            day("since")
        ),
        "reach_missing" => format!(
            "The reach of {} has not come in for two days, though its follower count has. Signing in to the account again usually fixes it.",
            text("account")
        ),
        "measure_late" => format!(
            "Posts whose first-day numbers have not come in ({}): {}",
            number("posts"),
            v["items"]
                .as_array()
                .map(|items| items.iter().map(post).collect::<Vec<_>>().join(", "))
                .unwrap_or_default()
        ),
        "reach_jump" => format!(
            "{} reached {} people on {}. The median of the last two weeks is {}.",
            text("account"),
            number("value"),
            day("day"),
            number("usual")
        ),
        "followers_jump" => format!(
            "The followers of {} went from {} to {} in one day.",
            text("account"),
            number("usual"),
            number("value")
        ),
        "post_jump" => format!(
            "{} reached {} people. The median of the account’s recent posts is {}.",
            post(v),
            number("value"),
            number("usual")
        ),
        "work_old" => format!("Jobs waiting for more than a week: {}.", number("jobs")),
        "agent_absent" => format!(
            "The agent {} has not come since {}. The work it does may be waiting.",
            text("agent"),
            text("since")
        ),
        "cards_due" => format!(
            "Knowledge base cards past their check day ({}): {}. If they still hold, press “Still right” on the card.",
            number("cards"),
            v["items"]
                .as_array()
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|i| i["title"].as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default()
        ),
        "setup_late" => {
            let steps: Vec<&str> = v["steps"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| step_words(s.as_str()?))
                .collect();
            format!(
                "Some steps of the start plan are overdue: {}.",
                steps.join(", ")
            )
        }
        "one_manager" => "Only one person can manage the account. If they cannot sign in, nobody can: add a second manager.".to_owned(),
        "access_review" => match v["idle"].as_i64().unwrap_or(0) {
            0 => "It is time to review who can reach what.".to_owned(),
            n => format!("It is time to review who can reach what. Agent connections unused for a month: {n}."),
        },
        "data_request_due" => format!(
            "Personal data requests waiting for an answer: {}. The first is due on {}.",
            number("requests"),
            day("due")
        ),
        "keep_past" => format!(
            "People whose data is past the time it may be kept: {}. Open the Setup screen to erase them.",
            number("people")
        ),
        "ad_stopped_by_rule" => format!(
            "The ad “{}” was stopped by its own stop rule: it spent {} and results cost too much. Whether it goes on is your decision.",
            text("campaign"),
            money(v["spent_minor"].as_i64().unwrap_or_default(), v["currency"].as_str())
        ),
        "ad_rejected" => format!(
            "The ad platform rejected an image or a text of the ad “{}”. The agent is preparing a new one.",
            text("campaign")
        ),
        "ad_page_broken" => format!(
            "The page the ad “{}” leads to does not open. Stop the ad until it is fixed.",
            text("campaign")
        ),
        "expense_waiting" => format!(
            "Expenses waiting for your approval: {}. Nothing is spent without it.",
            number("expenses")
        ),
        _ => return None,
    })
}

/// A step of the first thirty days, as an email names it (`usecases::setup`).
fn step_words(key: &str) -> Option<&'static str> {
    Some(match key {
        "intake" => "the welcome form",
        "call" => "the first call",
        "accounts" => "connecting the accounts",
        "managers" => "a second manager",
        "agent" => "connecting the agent",
        "cards" => "the first cards of the knowledge base",
        "owners" => "who answers for what",
        "two_step" => "two-step sign-in",
        "materials" => "the first photos and videos",
        "plan" => "the first post plan",
        "first_post" => "the first post",
        "review" => "the day 30 call",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use time::macros::{date, datetime};
    use uuid::Uuid;

    fn notice(kind: &str, data: Value) -> NoticeRow {
        NoticeRow {
            key: kind.into(),
            kind: kind.into(),
            data,
            at: datetime!(2027-01-02 09:00 UTC),
            mailed_at: None,
            cleared_at: None,
        }
    }

    #[test]
    fn one_notice_is_its_own_subject() {
        let jump = notice(
            "reach_jump",
            json!({ "account": "Instagram (Dükkân)", "day": "2027-01-01", "value": 1250, "usual": 90 }),
        );
        let (subject, text) = notice_words(
            std::slice::from_ref(&jump),
            "Dükkân",
            Some("https://jeeta.example"),
        );
        assert_eq!(
            subject,
            "Dükkân: Instagram (Dükkân) reached 1,250 people on 1 January"
        );
        assert!(text.ends_with("two weeks is 90.\n\nDetails: https://jeeta.example/results"));
        let old = notice("work_old", json!({ "jobs": 3 }));
        let (subject, text) = notice_words(&[jump, old], "Dükkân", None);
        assert_eq!(subject, "Dükkân: 2 things to know");
        assert!(text.ends_with("Jobs waiting for more than a week: 3."));
    }

    #[test]
    fn a_report_is_read_in_two_minutes() {
        let facts = Facts {
            now: Sums {
                posts: 12,
                reach: Some(1250),
                followers: Some(80),
                ..Sums::default()
            },
            before: Sums {
                posts: 9,
                followers: Some(68),
                ..Sums::default()
            },
            ..Facts::default()
        };
        let row = ReviewRow {
            id: Uuid::nil(),
            kind: "month".into(),
            from: date!(2026 - 12 - 01),
            to: date!(2026 - 12 - 31),
            facts: serde_json::to_value(facts).unwrap(),
            words: json!({
                "summary": "12 paylaşım çıktı.",
                "goals": [{ "text": "Ayda 20 sipariş", "now": "3" }],
                "decisions": [{ "text": "Haftada bir video", "because": "videolar iki kat ulaştı" }],
                "questions": [{ "text": "Şubatta kampanya var mı?" }],
            }),
            written_by: jt_ledger::Actor::System {
                component: "test".into(),
            },
            written_at: datetime!(2027-01-01 09:00 UTC),
            mailed_at: None,
            link: None,
            answer: None,
        };
        let (subject, text) = report_words(&row, "Dükkân", Some("https://j.example/rapor/x"), None);
        assert_eq!(
            subject,
            "Dükkân: monthly report, 1 December - 31 December 2026"
        );
        assert_eq!(
            text,
            "12 paylaşım çıktı.\n\
             \n\
             NUMBERS\n\
             Posts: 12 (previous period: 9)\n\
             Reach: 1,250 (previous period: unknown)\n\
             Followers: 80 (previous period: 68)\n\
             \n\
             GOALS\n\
             1. Ayda 20 sipariş: 3\n\
             \n\
             DECISIONS\n\
             1. Haftada bir video: videolar iki kat ulaştı\n\
             \n\
             OUR QUESTIONS FOR YOU\n\
             1. Şubatta kampanya var mı?\n\
             \n\
             The whole report: https://j.example/rapor/x"
        );
    }
}

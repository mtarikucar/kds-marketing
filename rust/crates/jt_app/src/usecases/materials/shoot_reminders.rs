//! Reminders of what has to be filmed ([`jt_studio::SHOOT_REMINDER_DAYS`] days before the last
//! day), by email to whoever films: the person named for it, or the people who run the workspace
//! while nobody with an address is. One email holds everything that is due, and what can be filmed
//! on the same visit for the coming weeks ([`jt_studio::SHOOT_BATCH_DAYS`]), so one filming day is
//! enough. It leads to the shoot page while its link is open.
//!
//! Which reminder went out is kept on the request ([`jt_studio::ShootPlan`]), written before the
//! email and taken back only when none can have gone out, so nobody is reminded twice of the same
//! day. Moving the day reminds anew.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use jt_studio::{SHOOT_BATCH_DAYS, ShootReminder, ShootRequest, day_words};
use jt_tenancy::WorkspaceId;
use time::{Date, OffsetDateTime};

use super::library::{ShootRow, to_film};
use crate::error::AppError;
use crate::usecases::content::posts::first_line;
use crate::usecases::inbox::notices::recipients;
use crate::usecases::social::posts as post_rules;
use crate::usecases::social::weekly_report::mail_all;
use crate::usecases::{Deps, modules};

/// The local hours reminders go out between.
const HOURS: std::ops::Range<u8> = 9..20;
/// A refused email is tried again only in the first of them: the next reminder is days away, and
/// a broken mailbox must not be knocked on all day.
const RETRY_BEFORE: u8 = 10;
/// The most lines of an email's list.
const MAX_LINES: usize = 20;

/// Sends the reminders due now: how many emails' worth of people were reminded.
pub async fn remind(d: &Deps, ws: WorkspaceId, now: OffsetDateTime) -> Result<u64, AppError> {
    if d.apps.account_mailbox().is_none() {
        return Ok(0);
    }
    let mut r = d.uow.tenant(ws).await?;
    let settings = r.studio_posts().posting_settings().await?;
    let tz = post_rules::zone_or_default(&settings.tz);
    let hour = local_hour(tz, now);
    if !HOURS.contains(&hour) {
        return Ok(0);
    }
    let registry = r.workspace().module_registry().await?;
    if !modules::installed_in(registry.as_ref(), modules::MATERIALS)? {
        return Ok(0);
    }
    let today = post_rules::local_day(tz, now);
    let due = |row: &ShootRow| row.by.and_then(|by| row.request.plan.reminder(by, today));
    if !to_film(r.as_mut())
        .await?
        .iter()
        .any(|(row, _)| due(row).is_some())
    {
        return Ok(0);
    }
    // Claimed under the control's lock, as the plan itself is written.
    r.studio_control().lock_control().await?;
    let rows: Vec<ShootRow> = to_film(r.as_mut())
        .await?
        .into_iter()
        .map(|(row, _)| row)
        .collect();
    let managers = if settings.policy.weekly_report {
        recipients(r.as_mut()).await?
    } else {
        Vec::new()
    };
    // Everything of one person, whatever is due of it or not.
    let mut people: BTreeMap<Option<String>, Vec<ShootRow>> = BTreeMap::new();
    for row in rows {
        let email = row.person.as_ref().and_then(|p| p.email.clone());
        people.entry(email).or_default().push(row);
    }
    let link = super::shoot_page::open_path(d, r.as_mut(), ws, now).await?;
    let business = r.workspace().get().await?.business();
    let base = d
        .apps
        .public_base_url()
        .map(|u| u.as_str().trim_end_matches('/').to_owned());
    let page = base
        .as_deref()
        .map(|b| format!("{b}{}", link.as_deref().unwrap_or("/social")));

    let mut letters = Vec::new();
    for (email, rows) in people {
        let outsider = email.is_some();
        let to = email.map_or_else(|| managers.clone(), |e| vec![e]);
        let claims: Vec<(ShootRequest, ShootReminder)> = rows
            .iter()
            .filter_map(|row| Some((row.request.clone(), due(row)?)))
            .collect();
        if to.is_empty() || claims.is_empty() {
            continue;
        }
        for (request, mark) in &claims {
            let mut request = request.clone();
            request.plan.reminded = Some(*mark);
            r.studio_materials().update_shoot_request(request).await?;
        }
        // Whoever has no account gets only an address that opens without one.
        let page = page.as_deref().filter(|_| link.is_some() || !outsider);
        let (subject, text) = words(&business, &rows, today, page);
        letters.push((to, subject, text, claims));
    }
    r.commit().await?;

    let mut reminded = 0;
    for (n, (to, subject, text, claims)) in letters.into_iter().enumerate() {
        let about = format!("shoot.{today}.{hour}.{n}");
        if mail_all(d, ws, to, (&subject, &text), &about).await {
            reminded += 1;
        } else if hour < RETRY_BEFORE {
            let mut r = d.uow.tenant(ws).await?;
            r.studio_control().lock_control().await?;
            for (was, mark) in claims {
                let current = r.studio_materials().get_shoot_request(was.id).await?;
                if let Some(mut q) = current
                    && q.plan.reminded == Some(mark)
                {
                    q.plan.reminded = was.plan.reminded;
                    r.studio_materials().update_shoot_request(q).await?;
                }
            }
            r.commit().await?;
        }
    }
    Ok(reminded)
}

fn local_hour(tz: chrono_tz::Tz, now: OffsetDateTime) -> u8 {
    let start = post_rules::day_start(tz, post_rules::local_day(tz, now));
    u8::try_from((now - start).whole_hours()).unwrap_or(0)
}

/// The email of what one person films: the nearest day in the subject, each thing with its last
/// day, the later ones as what the same visit can cover.
fn words(business: &str, rows: &[ShootRow], today: Date, page: Option<&str>) -> (String, String) {
    let mut dated: Vec<(Date, &ShootRow)> = rows
        .iter()
        .filter_map(|row| Some((row.by?, row)))
        .filter(|(by, _)| *by >= today && (*by - today).whole_days() <= SHOOT_BATCH_DAYS)
        .collect();
    dated.sort_by_key(|(by, row)| (*by, row.request.id));
    let first = dated.first().map_or(today, |(by, _)| *by);
    let left = (first - today).whole_days();
    let when = match left {
        0 => "today is the last day".to_owned(),
        1 => "tomorrow is the last day".to_owned(),
        n => format!("{n} days left"),
    };
    let subject = format!("{business}: filming, {when} ({})", day_words(first));
    let mut text = String::new();
    let name = rows
        .iter()
        .find_map(|row| row.person.as_ref())
        .map(|p| p.name.as_str());
    if let Some(name) = name {
        let _ = writeln!(text, "Hello {name},\n");
    }
    let (soon, later): (Vec<_>, Vec<_>) = dated
        .into_iter()
        .partition(|(by, _)| (*by - today).whole_days() <= jt_studio::SHOOT_REMINDER_DAYS[0]);
    let list = |text: &mut String, items: &[(Date, &ShootRow)]| {
        for (by, row) in items.iter().take(MAX_LINES) {
            let _ = writeln!(
                text,
                "• {} (by {})",
                first_line(&row.request.text),
                day_words(*by)
            );
        }
    };
    let _ = writeln!(text, "To film next:");
    list(&mut text, &soon);
    if !later.is_empty() {
        let _ = writeln!(
            text,
            "\nFilm these the same day and the weeks ahead are ready too:"
        );
        list(&mut text, &later);
    }
    if let Some(page) = page {
        let _ = writeln!(text, "\nOpen it on your phone, film and send: {page}");
    }
    (subject, text)
}

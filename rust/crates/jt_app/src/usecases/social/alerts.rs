//! What an agency tells its client the same day (the owner, 26 December 2026): a post that was
//! planned and did not go out, and an account Jeeta can no longer post to. Read with the plan
//! (`studio_plan`, every 10 minutes); one email holds everything new, and each thing is told once:
//! a post for good, an account again only when it was lost after it had worked in between.
//!
//! It goes to the people who run the workspace, like the weekly report, and is turned off with
//! it. What was told is a ledger entry, written once an email went out (or may have).
use std::collections::BTreeSet;
use std::fmt::Write as _;

use jt_capability::StoredStatus;
use jt_connector::Provider;
use jt_studio::{
    PublishAttempt, PublishOutcome, RedactedPublishError, RetirementReason, SlotState,
    supported_formats,
};
use jt_tenancy::WorkspaceId;
use serde_json::json;
use time::{Duration, OffsetDateTime};

use crate::{
    error::AppError,
    ports::{CapabilityFilter, LedgerFilter, TenantRepos},
    usecases::{
        Deps,
        connector::reconnect_required,
        content::posts::{first_line, platform_name},
        failure::publish_category,
        ledger_entry, modules,
        results::measure::system_ctx,
        social::{posts as post_rules, weekly_report},
    },
};

const ACTIONS: &str = "social.alert.";
const POST: &str = "social.alert.post_not_out";
const ACCOUNT: &str = "social.alert.account_lost";
const LEDGER_PAGE: u32 = 500;
/// How long after its time a post that did not go out is still news.
const NEWS_FOR: Duration = Duration::hours(36);
/// How long an unclear answer of the platform may take to clear up by itself.
const UNCLEAR_FOR: Duration = Duration::hours(2);

/// One thing to tell: its line, and the ledger entry that says it was told.
struct News {
    action: &'static str,
    subject: (&'static str, String),
    line: String,
}

/// Why an attempt that is not sent again left nothing on the account, in the owner's words.
fn why(e: RedactedPublishError) -> &'static str {
    use RedactedPublishError as E;
    match e {
        E::Auth => "the account's permission has ended and it needs a new sign-in",
        E::Permission => {
            "the account has no permission to post; sign in again and grant every permission"
        }
        E::AccountRestricted => {
            "the platform has restricted this account; open its app and do what it asks"
        }
        E::MediaUnfetched => "the platform could not download the picture",
        E::AppNotAudited => "the platform does not allow this account to post directly yet",
        E::Throttle | E::Transient | E::Unknown | E::Internal => {
            "the platform could not be reached after several tries"
        }
        E::Permanent | E::Policy => "the platform did not accept the post",
    }
}

/// Why a post whose time passed is not on its account, if it is not and nothing is under way.
fn not_out(attempts: &[&PublishAttempt], now: OffsetDateTime) -> Option<&'static str> {
    let mut reason = None;
    for a in attempts {
        if a.retry_at().is_some() {
            return None;
        }
        match a.outcome()? {
            PublishOutcome::Failed(e) | PublishOutcome::Refused(e) => {
                reason = Some(why(publish_category(*e, a.failure_reason())));
            }
            PublishOutcome::Unknown(_)
                if a.observed_at().unwrap_or(a.claimed_at()) + UNCLEAR_FOR <= now =>
            {
                reason = Some(
                    "the platform gave no clear answer; look at the account to see whether it went out",
                );
            }
            _ => return None,
        }
    }
    reason
}

async fn news(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
) -> Result<(Vec<News>, Vec<News>), AppError> {
    let told = r
        .ledger()
        .list(LedgerFilter {
            action_prefix: Some(ACTIONS.into()),
            actor_kind: None,
            agent_connection_id: None,
            limit: LEDGER_PAGE,
            before_id: None,
        })
        .await?;
    let told_at = |action: &str, id: &str| {
        told.iter()
            .filter(|row| {
                row.entry.action.as_str() == action
                    && row.entry.subject.as_ref().is_some_and(|s| s.id == id)
            })
            .map(|row| row.entry.at)
            .max()
    };
    let accounts: Vec<_> = r
        .capabilities()
        .list(CapabilityFilter::default())
        .await?
        .into_iter()
        .filter(|c| c.status != StoredStatus::Retired && !supported_formats(&c.kind_key).is_empty())
        .collect();

    let mut lost = Vec::new();
    for c in accounts.iter().filter(|c| reconnect_required(c)) {
        let id = c.id.to_string();
        if told_at(ACCOUNT, &id).is_some_and(|at| c.last_verified_at.is_none_or(|ok| ok <= at)) {
            continue;
        }
        let platform = platform_name(&c.kind_key);
        lost.push(News {
            action: ACCOUNT,
            subject: ("capability", id),
            line: match c.name.trim() {
                "" => platform.to_owned(),
                name => format!("{platform} ({name})"),
            },
        });
    }

    let posts: Vec<_> = r
        .studio_posts()
        .posts_from(now - NEWS_FOR)
        .await?
        .into_iter()
        .filter(|p| {
            p.publish_at <= now
                && p.publish_at + NEWS_FOR > now
                && p.retired
                    .as_ref()
                    .is_none_or(|x| x.reason == RetirementReason::MissedGrace)
                && told_at(POST, &p.slot_id.to_string()).is_none()
        })
        .collect();
    if posts.is_empty() {
        return Ok((lost, Vec::new()));
    }
    let ids: Vec<_> = posts.iter().map(|p| p.slot_id).collect();
    let slots = r.studio().get_slots(&ids).await?;
    let out: BTreeSet<_> = r
        .studio()
        .publications_of(&ids)
        .await?
        .into_iter()
        .map(|p| p.slot_id)
        .collect();
    let attempts = r.studio().slots_evidence(&ids).await?.0;
    let pieces = {
        let wanted: Vec<_> = slots.iter().map(|s| (s.id, s.revision)).collect();
        r.studio().get_pieces(&wanted).await?
    };
    let tz = post_rules::zone_or_default(&r.studio_posts().posting_settings().await?.tz);
    let mut missing = Vec::new();
    for p in &posts {
        let Some(slot) = slots.iter().find(|s| s.id == p.slot_id) else {
            continue;
        };
        if out.contains(&p.slot_id) {
            continue;
        }
        let of: Vec<_> = attempts
            .iter()
            .filter(|a| a.slot_id() == p.slot_id)
            .collect();
        let because = match (p.retired.is_some(), slot.state) {
            (true, _) => match not_out(&of, now) {
                Some(why) => why,
                None if of.is_empty() => "it was not ready to go out when its time came",
                None => continue,
            },
            (false, SlotState::Ready) => match not_out(&of, now) {
                Some(why) => why,
                None => continue,
            },
            _ => continue,
        };
        let title = of
            .first()
            .map(|a| first_line(&a.piece().text))
            .or_else(|| {
                pieces
                    .iter()
                    .find(|(id, _)| *id == p.slot_id)
                    .map(|(_, piece)| first_line(&piece.text))
            })
            .filter(|t| !t.is_empty());
        let platform = accounts
            .iter()
            .find(|c| c.id == p.capability_id)
            .map_or("Social media", |c| platform_name(&c.kind_key));
        let day = weekly_report::long_day(post_rules::local_day(tz, p.publish_at));
        let mut line = format!("{day}, {platform}");
        if let Some(title) = title {
            let _ = write!(line, ": “{title}”");
        }
        let _ = write!(line, "\n  Why: {because}.");
        missing.push(News {
            action: POST,
            subject: ("studio_slot", p.slot_id.to_string()),
            line,
        });
    }
    Ok((lost, missing))
}

/// What the email says: its subject after the business's name, and its text.
fn words(lost: &[News], missing: &[News], base: Option<&str>) -> (&'static str, String) {
    let subject = match (lost.is_empty(), missing.is_empty()) {
        (true, _) => "a planned post did not go out",
        (false, true) => "an account needs you to sign in again",
        (false, false) => "a post did not go out and an account needs a new sign-in",
    };
    let mut t = String::new();
    if !missing.is_empty() {
        t.push_str("POSTS THAT DID NOT GO OUT\n");
        for n in missing {
            let _ = writeln!(t, "{}", n.line);
        }
        if let Some(base) = base {
            let _ = writeln!(t, "Calendar: {base}/social");
        }
    }
    if !lost.is_empty() {
        if !t.is_empty() {
            t.push('\n');
        }
        t.push_str("ACCOUNTS THAT NEED A NEW SIGN-IN\n");
        for n in lost {
            let _ = writeln!(t, "{}", n.line);
        }
        t.push_str("No post goes out on this account until you sign in.\n");
        t.push_str(
            "If the sign-in is not accepted, open the platform's own app first: it may be asking you to verify the account.\n",
        );
        if let Some(base) = base {
            let _ = writeln!(t, "Sign in: {base}/connect");
        }
    }
    (subject, t.trim_end().to_owned())
}

/// Tells the people who run the workspace what went wrong since they were last told: `true` when
/// an email went out (or may have).
pub(crate) async fn tell(d: &Deps, ws: WorkspaceId, now: OffsetDateTime) -> Result<bool, AppError> {
    if d.apps.account_mailbox().is_none() || d.connectors.mail_sender(Provider::Mail).is_none() {
        return Ok(false);
    }
    let (lost, missing) = {
        let mut r = d.uow.tenant(ws).await?;
        let registry = r.workspace().module_registry().await?;
        if !modules::installed_in(registry.as_ref(), modules::SOCIAL)? {
            return Ok(false);
        }
        news(r.as_mut(), now).await?
    };
    let Some(first) = missing.first().or(lost.first()) else {
        return Ok(false);
    };
    let base = d
        .apps
        .public_base_url()
        .map(|u| u.as_str().trim_end_matches('/').to_owned());
    let (subject, text) = words(&lost, &missing, base.as_deref());
    let about = format!("alert.{}.{}", first.subject.1, now.unix_timestamp());
    if !weekly_report::mail_about_post(d, ws, subject, &text, &about).await? {
        return Ok(false);
    }
    let mut r = d.uow.tenant(ws).await?;
    for n in missing.iter().chain(&lost) {
        let (kind, id) = &n.subject;
        r.ledger()
            .append(ledger_entry(
                &system_ctx(ws, now),
                n.action,
                kind,
                id,
                json!({}),
            )?)
            .await?;
    }
    r.commit().await?;
    Ok(true)
}

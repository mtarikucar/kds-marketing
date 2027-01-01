//! What the people who run a workspace should know the same day: numbers that stopped coming, an
//! account or a post that suddenly does much better or worse, work nobody took for a week, an
//! agent that stopped coming, a knowledge card past its day, an expense that waits for a yes.
//!
//! Each look ([`look`], the `results_watch` job) answers what holds now as findings. One that
//! lasts (`holds`) is a notice until it is over; one that happened (a jump) is a notice of its
//! day. A notice is mailed once, gathered into at most one email a day (`super::mail`), and
//! stands on the module's screen while it holds.
use std::collections::BTreeSet;

use jt_capability::{Capability, StoredStatus};
use jt_connector::provider_for_kind;
use jt_ledger::Actor;
use jt_studio::{MeasurementStatus, supported_formats};
use jt_tenancy::{MembershipStatus, Permission, WorkspaceId};
use serde::Serialize;
use serde_json::{Value, json};
use time::{Date, Duration, OffsetDateTime};

use super::{SourceRow, facts, numbers, others};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::flow::GIVEN;
use crate::ports::results::NoticeRow;
use crate::ports::{ApiKeyStatus, CapabilityFilter, TenantRepos};
use crate::usecases::knowledge::checks;
use crate::usecases::social::posts as post_rules;
use crate::usecases::work::{self, WorkKind};
use crate::usecases::{Deps, budget, hash_token, modules, outside, seats, setup, wake};

/// A post's first numbers come a day after it; this much later they are late.
const MEASURED_BY: Duration = Duration::hours(26);
/// How far back late numbers and jumps of posts are looked for.
const POSTS_BACK: Duration = Duration::days(7);
/// Work that waited this long is late.
const WORK_WAITS: Duration = Duration::days(7);
/// An agent may come this much after its usual time before it is missed, and never sooner than a
/// day after it was last here.
const LATE_BY: Duration = Duration::hours(6);
/// How many earlier days a day's reach is held against, and how many of them must be known.
const DAYS_BEFORE: i64 = 14;
const DAYS_KNOWN: usize = 7;
/// How far back other modules' daily numbers are read, so that a channel that stopped is told of
/// until somebody has had time to act.
const OTHERS_BACK: Duration = Duration::days(30);
/// Fewer other posts of the account than this and a post stands out of nothing.
const POSTS_KNOWN: usize = 5;
/// Below this usual reach a day three times it is still chance.
const REACH_MIN: i64 = 30;
/// How long something that happened stands on the screen.
pub(crate) const STANDS: Duration = Duration::days(7);
/// The most items one notice names.
const MAX_ITEMS: usize = 10;
/// The most agents whose work is looked at.
const MAX_AGENTS: usize = 8;

/// Something found on a look.
#[derive(Clone, Debug, PartialEq)]
struct Finding {
    key: String,
    kind: &'static str,
    data: Value,
    /// It is so until it stops being found; otherwise it happened once.
    holds: bool,
}

/// A notice as the module's screen shows it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NoticeOut {
    pub kind: String,
    pub data: Value,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// What stands at `now`: what still holds and what happened in the last days.
pub(crate) async fn standing(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
) -> Result<Vec<NoticeOut>, AppError> {
    Ok(r.results()
        .notices(now - STANDS)
        .await?
        .into_iter()
        .filter(|n| n.cleared_at.is_none())
        .map(|n| NoticeOut {
            kind: n.kind,
            data: n.data,
            at: n.at,
        })
        .collect())
}

/// Looks at `ws` once and keeps what it found. Answers how many notices are new.
pub(crate) async fn look(d: &Deps, ws: WorkspaceId, now: OffsetDateTime) -> Result<u64, AppError> {
    // Read first, each view of the pending work in a bundle of its own.
    let waiting = waiting(d, ws, now).await?;
    let mut r = d.uow.tenant(ws).await?;
    let mut found = Vec::new();
    // A connection that stopped concerns every module: messages wait behind it as posts do.
    let capabilities = r.capabilities().list(CapabilityFilter::default()).await?;
    let registry = r.workspace().module_registry().await?;
    let social = modules::installed_in(registry.as_ref(), modules::SOCIAL)?;
    for (key, c) in setup::broken(&capabilities) {
        // An account that posts has its own email (`social::alerts`): this one only shows it.
        let told = social && !supported_formats(&c.kind_key).is_empty();
        found.push(Finding {
            key,
            kind: "account_reconnect",
            data: json!({ "account": account_name(c), "told": told }),
            holds: true,
        });
    }
    if social {
        numbers_and_jumps(d, r.as_mut(), now, &mut found).await?;
    }
    others_numbers(r.as_mut(), now, &mut found).await?;
    old_work(r.as_mut(), &waiting, now, &mut found).await?;
    absent_agents(r.as_mut(), now, &mut found).await?;
    past_cards(r.as_mut(), now, &mut found).await?;
    waiting_expenses(r.as_mut(), &mut found).await?;
    if modules::installed_in(registry.as_ref(), modules::ADS)? {
        for (key, kind, data) in crate::usecases::ads::report::findings(r.as_mut(), now).await? {
            found.push(Finding {
                key,
                kind,
                data,
                holds: true,
            });
        }
    }
    for (kind, data) in setup::findings(d, r.as_mut(), ws, now).await? {
        found.push(Finding {
            key: kind.into(),
            kind,
            data,
            holds: true,
        });
    }

    let before = r.results().notices(now - STANDS).await?;
    let mut new = 0;
    for f in &found {
        let old = before.iter().find(|n| n.key == f.key);
        let row = match old {
            // The same thing still: its count may have changed, its day has not.
            Some(n) if n.cleared_at.is_none() => {
                if n.data == f.data || !f.holds {
                    continue;
                }
                NoticeRow {
                    data: f.data.clone(),
                    ..n.clone()
                }
            }
            _ => {
                new += 1;
                NoticeRow {
                    key: f.key.clone(),
                    kind: f.kind.to_owned(),
                    data: f.data.clone(),
                    at: now,
                    mailed_at: None,
                    cleared_at: None,
                }
            }
        };
        r.results().save_notice(&row).await?;
    }
    for n in before {
        let over = if happened(&n.kind) {
            now - n.at >= STANDS
        } else {
            !found.iter().any(|f| f.key == n.key)
        };
        if n.cleared_at.is_none() && over {
            r.results()
                .save_notice(&NoticeRow {
                    cleared_at: Some(now),
                    ..n
                })
                .await?;
        }
    }
    r.commit().await?;
    Ok(new)
}

/// The kinds that happened on a day, against those that hold for a while.
fn happened(kind: &str) -> bool {
    matches!(kind, "followers_jump" | "reach_jump" | "post_jump")
}

fn account_name(c: &Capability) -> String {
    let platform = crate::usecases::content::posts::platform_name(&c.kind_key);
    match c.name.trim() {
        "" => platform.to_owned(),
        name => format!("{platform} ({name})"),
    }
}

/// Whether `value` is three times `usual` or a third of it.
fn jumped(value: i64, usual: i64) -> bool {
    value >= usual.saturating_mul(3) || value.saturating_mul(3) <= usual
}

/// The middle of the `earlier` days' reach, when enough of them are known and `value` is far from
/// it.
fn far_from(value: i64, earlier: impl Iterator<Item = i64>) -> Option<i64> {
    let earlier: Vec<f64> = earlier.map(|v| v as f64).collect();
    if earlier.len() < DAYS_KNOWN {
        return None;
    }
    let usual = numbers::whole(numbers::median(earlier)?);
    (usual >= REACH_MIN && jumped(value, usual)).then_some(usual)
}

fn day_jump(account: &str, day: Date, value: i64, usual: i64) -> Value {
    json!({ "account": account, "day": day.to_string(), "value": value, "usual": usual })
}

/// What a notice says of a post far from the middle of the account's others; `None` for one that
/// is not.
fn post_jump(p: &SourceRow, url: Option<&str>) -> Option<Value> {
    let view = p.post.as_ref().filter(|v| v.own_posts >= POSTS_KNOWN)?;
    let (value, usual) = (numbers::seen(p)?, view.own_median?);
    (usual >= REACH_MIN && jumped(value, usual))
        .then(|| json!({ "title": p.label, "url": url, "value": value, "usual": usual }))
}

/// The same looks at what modules that are not Jeeta's own measured (`super::others`): a channel
/// whose daily numbers stopped or jumped, and a post far from the others its writer measured.
async fn others_numbers(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
    found: &mut Vec<Finding>,
) -> Result<(), AppError> {
    let tz = post_rules::zone_or_default(&r.studio_posts().posting_settings().await?.tz);
    let today = post_rules::local_day(tz, now);
    let records = others::results(r, (now - OTHERS_BACK, now)).await?;
    for (channel, days) in others::channels(&records, tz) {
        let Some((&last, _)) = days.last_key_value() else {
            continue;
        };
        // One that never came day by day has not stopped.
        if today - last >= Duration::days(2) {
            if days.len() >= DAYS_KNOWN {
                found.push(Finding {
                    key: notice_key("unread", &[&channel.measured_by, &channel.name]),
                    kind: "account_unread",
                    data: json!({
                        "account": channel.name,
                        "since": last.to_string(),
                        // An agent's or a person's own numbers have no module to look at.
                        "module": (outside::who(&channel.measured_by).is_none()
                            && !channel.measured_by.starts_with(GIVEN))
                        .then_some(&channel.measured_by),
                    }),
                    holds: true,
                });
            }
            continue;
        }
        if let Some((&day, &value)) = days.range(..today).next_back()
            && let before = day - Duration::days(DAYS_BEFORE)
            && let Some(usual) = far_from(value, days.range(before..day).map(|(_, n)| *n))
        {
            found.push(Finding {
                key: notice_key(
                    "reach",
                    &[&channel.measured_by, &channel.name, &day.to_string()],
                ),
                kind: "reach_jump",
                data: day_jump(&channel.name, day, value, usual),
                holds: false,
            });
        }
    }
    let (goal, _) = super::goal_of(r).await?;
    for p in others::posts(r, &records, &goal).await? {
        // As old as Jeeta's own must be: a first low count is no fall.
        if p.published_at
            .is_some_and(|at| now - at >= Duration::hours(24) && now - at <= POSTS_BACK)
            && let Some(data) = post_jump(&p, p.url.as_deref())
        {
            found.push(Finding {
                key: notice_key("post", &[&p.source]),
                kind: "post_jump",
                data,
                holds: false,
            });
        }
    }
    Ok(())
}

/// A notice's key out of names others chose: of one length whatever they are.
fn notice_key(what: &str, names: &[&str]) -> String {
    format!("{what}:{}", &hash_token(&names.join("\n"))[..32])
}

async fn numbers_and_jumps(
    d: &Deps,
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
    found: &mut Vec<Finding>,
) -> Result<(), AppError> {
    let settings = r.studio_posts().posting_settings().await?;
    let tz = post_rules::zone_or_default(&settings.tz);
    let today = post_rules::local_day(tz, now);
    let accounts: Vec<Capability> = r
        .capabilities()
        .list(CapabilityFilter::default())
        .await?
        .into_iter()
        .filter(|c| {
            c.status != StoredStatus::Retired
                && !supported_formats(&c.kind_key).is_empty()
                && !settings.paused_capability_ids.contains(&c.id)
                && provider_for_kind(&c.kind_key)
                    .is_some_and(|p| d.connectors.insights(p).is_some())
        })
        .collect();
    let mut readable = BTreeSet::new();
    for c in &accounts {
        let name = account_name(c);
        if c.connector_public["reconnect_required"] == true {
            // Said by the look at the connections.
            continue;
        }
        readable.insert(c.id);
        let days = r
            .studio_posts()
            .account_days(c.id, today - Duration::days(DAYS_BEFORE + 1), today)
            .await?;
        let Some(last) = days.last() else {
            // An account never read is one just connected, or one whose platform gives nothing.
            continue;
        };
        if today - last.day >= Duration::days(2) {
            found.push(Finding {
                key: format!("unread:{}", c.id),
                kind: "account_unread",
                data: json!({ "account": name, "since": last.day.to_string() }),
                holds: true,
            });
            continue;
        }
        let reach: Vec<Option<i64>> = days.iter().map(|d| d.numbers.reach).collect();
        // It gave its reach before and has not for two days while its followers still come.
        if reach.len() > 2
            && reach[reach.len() - 2..].iter().all(Option::is_none)
            && reach.iter().any(Option::is_some)
            && last.numbers.followers.is_some()
        {
            found.push(Finding {
                key: format!("reach:{}", c.id),
                kind: "reach_missing",
                data: json!({ "account": name }),
                holds: true,
            });
        }
        // Today is not over: the last whole day is held against those before it.
        if let Some(n) = days.iter().rposition(|d| d.day < today)
            && let Some(value) = days[n].numbers.reach
        {
            let earlier = days[..n].iter().filter_map(|d| d.numbers.reach);
            if let Some(usual) = far_from(value, earlier) {
                found.push(Finding {
                    key: format!("reach:{}:{}", c.id, days[n].day),
                    kind: "reach_jump",
                    data: day_jump(&name, days[n].day, value, usual),
                    holds: false,
                });
            }
        }
        if days.len() > 1
            && let (Some(was), Some(is)) = (
                days[days.len() - 2].numbers.followers,
                last.numbers.followers,
            )
            && (is - was).abs() >= 10
            && (is - was).abs() * 20 >= was
        {
            found.push(Finding {
                key: format!("followers:{}:{}", c.id, last.day),
                kind: "followers_jump",
                data: json!({
                    "account": name,
                    "day": last.day.to_string(),
                    "value": is,
                    "usual": was,
                }),
                holds: false,
            });
        }
    }

    // Posts: numbers that did not come, and one far from the account's own middle.
    let posts = facts::posts_between(r, now - POSTS_BACK, now).await?;
    let published: Vec<_> = r
        .studio()
        .publications_between(now - POSTS_BACK, now + Duration::SECOND)
        .await?
        .into_iter()
        .filter(|p| readable.contains(&p.capability_id))
        .collect();
    let slots: Vec<_> = published.iter().map(|p| p.slot_id).collect();
    let (_, measurements) = r.studio().slots_evidence(&slots).await?;
    let row = |id: jt_studio::PublicationId| {
        let source = format!("post:{}", id.0);
        posts.iter().find(move |p| p.source == source)
    };
    let mut late = Vec::new();
    for p in &published {
        // The platform answered, with or without numbers.
        let answered = measurements
            .iter()
            .any(|m| m.publication_id == Some(p.id) && m.status != MeasurementStatus::Failed);
        let title = row(p.id).map_or("", |x| x.label.as_str());
        if !answered && now - p.published_at >= MEASURED_BY {
            late.push(json!({ "title": title, "url": p.url }));
        }
        if let Some(x) = row(p.id)
            && now - p.published_at >= Duration::hours(24)
            && let Some(data) = post_jump(x, p.url.as_ref().map(|u| u.as_str()))
        {
            found.push(Finding {
                key: format!("post:{}", p.id.0),
                kind: "post_jump",
                data,
                holds: false,
            });
        }
    }
    if !late.is_empty() {
        let posts = late.len();
        late.truncate(MAX_ITEMS);
        found.push(Finding {
            key: "measure_late".into(),
            kind: "measure_late",
            data: json!({ "posts": posts, "items": late }),
            holds: true,
        });
    }
    Ok(())
}

/// A waiting item under one name for as long as it waits: its kind and what it is about, never a
/// count or a revision. `None` for one that only counts: other items take the place of those done.
fn waits_as(kind: &WorkKind) -> Option<(String, String)> {
    // The reports and the plan are whole jobs; a shoot waits for its day, and the weekly email
    // and the shoot list ask for it.
    if matches!(kind, WorkKind::StudioShootRequest { .. }) {
        return None;
    }
    let v = serde_json::to_value(kind).ok()?;
    let name = v["kind"].as_str()?.to_owned();
    let ids: Vec<&str> = v
        .as_object()?
        .iter()
        .filter(|(k, _)| k.ends_with("_id") || *k == "review")
        .filter_map(|(_, v)| v.as_str())
        .collect();
    if ids.is_empty() && !matches!(kind, WorkKind::IdeasPlanAhead(_)) {
        return None;
    }
    Some((format!("{name}:{}", ids.join(":")), name))
}

/// What waits for the workspace's agents and for its owner, each as it is asked for.
async fn waiting(
    d: &Deps,
    ws: WorkspaceId,
    now: OffsetDateTime,
) -> Result<Vec<(String, String)>, AppError> {
    let views = {
        let mut r = d.uow.tenant(ws).await?;
        let mut views = Vec::new();
        let connections = r.agent_connections().list().await?;
        for key in r.api_keys().list().await? {
            if key.status != ApiKeyStatus::Active {
                continue;
            }
            let Some(c) = connections
                .iter()
                .filter(|c| c.api_key_id == key.id)
                .max_by_key(|c| c.last_seen_at)
            else {
                continue;
            };
            views.push((
                c.last_seen_at,
                Ctx {
                    workspace_id: ws,
                    actor: Actor::Agent {
                        connection_id: c.id,
                        user_id: key.issued_by,
                    },
                    permissions: key.scopes,
                    role_key: None,
                    now,
                    agent_connection_id: Some(c.id),
                },
            ));
        }
        views.sort_by_key(|(seen, _)| std::cmp::Reverse(*seen));
        views.truncate(MAX_AGENTS);
        let mut views: Vec<Ctx> = views.into_iter().map(|(_, ctx)| ctx).collect();
        for m in r.memberships().list().await? {
            if m.status != MembershipStatus::Active {
                continue;
            }
            let Some(user_id) = m.user_id else { continue };
            let Some(role) = r
                .roles()
                .list()
                .await?
                .into_iter()
                .find(|x| x.key == m.role_key)
            else {
                continue;
            };
            if role.permissions.contains(&Permission::TeamManage) {
                views.push(Ctx {
                    workspace_id: ws,
                    actor: Actor::Human { user_id },
                    permissions: role.permissions,
                    role_key: Some(role.key),
                    now,
                    agent_connection_id: None,
                });
                break;
            }
        }
        views
    };
    let mut out = BTreeSet::new();
    for ctx in &views {
        if ctx.permissions.contains(&Permission::WorkspaceRead) {
            let pending = work::pending(d, ctx).await?;
            out.extend(pending.items.iter().filter_map(|i| waits_as(&i.kind)));
        }
    }
    Ok(out.into_iter().collect())
}

/// The knowledge cards nobody looked at since their day: what the agents write from may be stale.
async fn past_cards(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
    found: &mut Vec<Finding>,
) -> Result<(), AppError> {
    let past = checks::past(r, now).await?;
    if past.is_empty() {
        return Ok(());
    }
    let items: Vec<Value> = past
        .iter()
        .take(MAX_ITEMS)
        .map(|(c, _)| json!({ "title": c.title }))
        .collect();
    found.push(Finding {
        key: "cards_due".into(),
        kind: "cards_due",
        data: json!({ "cards": past.len(), "items": items }),
        holds: true,
    });
    Ok(())
}

/// The expenses an agent asked for that no person has answered.
async fn waiting_expenses(
    r: &mut dyn TenantRepos,
    found: &mut Vec<Finding>,
) -> Result<(), AppError> {
    let mut expenses = 0;
    for item in r.budget().list_items().await? {
        if item.retired_at.is_none() {
            expenses += budget::waiting_expenses(r, &item).await?.len();
        }
    }
    if expenses > 0 {
        found.push(Finding {
            key: "expense_waiting".into(),
            kind: "expense_waiting",
            data: json!({ "expenses": expenses }),
            holds: true,
        });
    }
    Ok(())
}

async fn old_work(
    r: &mut dyn TenantRepos,
    waiting: &[(String, String)],
    now: OffsetDateTime,
    found: &mut Vec<Finding>,
) -> Result<(), AppError> {
    let keys: Vec<String> = waiting.iter().map(|(k, _)| k.clone()).collect();
    let mut old: Vec<(OffsetDateTime, String)> = r
        .results()
        .work_seen(&keys, now)
        .await?
        .into_iter()
        .filter(|(_, since)| now - *since >= WORK_WAITS)
        .filter_map(|(key, since)| {
            let (_, kind) = waiting.iter().find(|(k, _)| *k == key)?;
            Some((since, kind.clone()))
        })
        .collect();
    if old.is_empty() {
        return Ok(());
    }
    old.sort();
    let jobs = old.len();
    let mut items: Vec<Value> = Vec::new();
    for (since, kind) in &old {
        // One line per kind: how many, and since when the first.
        match items.iter_mut().find(|i| i["work"] == kind.as_str()) {
            Some(i) => i["count"] = json!(i["count"].as_u64().unwrap_or(1) + 1),
            None => items.push(json!({
                "work": kind,
                "count": 1,
                "since": super::day_text(*since),
            })),
        }
    }
    items.truncate(MAX_ITEMS);
    found.push(Finding {
        key: "work_old".into(),
        kind: "work_old",
        data: json!({ "jobs": jobs, "items": items }),
        holds: true,
    });
    Ok(())
}

/// The agents that sit in a module's place and did not come when they usually do; without any
/// seat, whether the workspace's last agent stopped coming.
async fn absent_agents(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
    found: &mut Vec<Finding>,
) -> Result<(), AppError> {
    let fallback = r
        .workspace_policy()
        .read()
        .await?
        .agent_checkin_interval_minutes;
    let intervals = wake::intervals(r, fallback).await?;
    let connections = r.agent_connections().list().await?;
    let modules = modules::resolve(r.workspace().module_registry().await?)?.modules;
    let mut here = Vec::new();
    for key in r.api_keys().list().await? {
        if key.status != ApiKeyStatus::Active {
            continue;
        }
        let Some(seen) = connections
            .iter()
            .filter(|c| c.api_key_id == key.id)
            .map(|c| c.last_seen_at)
            .max()
        else {
            // Its key was made and never used: nobody has worked with it yet.
            continue;
        };
        let sits: Vec<&str> = modules
            .iter()
            .filter(|m| {
                m.installed
                    && connections
                        .iter()
                        .any(|c| c.api_key_id == key.id && seats::seated(m, c.id, Some(key.id)))
            })
            .map(|m| m.blueprint.id.as_str())
            .collect();
        let interval = intervals.get(&key.id).copied().unwrap_or(fallback);
        let away = Duration::hours(24).max(Duration::minutes(i64::from(interval)) + LATE_BY);
        here.push((key.id, key.name, seen, now - seen > away, sits));
    }
    let seated = here.iter().any(|(.., sits)| !sits.is_empty());
    let last = here.iter().map(|(_, _, seen, ..)| *seen).max();
    for (id, name, seen, away, sits) in here {
        if away && (!sits.is_empty() || (!seated && Some(seen) == last)) {
            found.push(Finding {
                key: format!("agent:{}", id.as_uuid()),
                kind: "agent_absent",
                data: json!({
                    "agent": name,
                    "since": super::day_text(seen),
                    "modules": sits,
                }),
                holds: true,
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jump_is_three_times_or_a_third() {
        assert!(jumped(300, 100) && jumped(33, 100));
        assert!(!jumped(299, 100) && !jumped(34, 100));
    }

    #[test]
    fn waiting_work_keeps_its_name_while_it_waits() {
        let id = uuid::Uuid::from_u128(7);
        let at = |expected_revision| WorkKind::StudioMaterialProduction {
            production_id: id,
            expected_revision,
        };
        assert_eq!(waits_as(&at(1)), waits_as(&at(2)));
        assert_eq!(
            waits_as(&at(1)).unwrap().0,
            format!("studio_material_production:{id}")
        );
        assert_eq!(waits_as(&WorkKind::KnowledgeEmpty), None);
    }
}

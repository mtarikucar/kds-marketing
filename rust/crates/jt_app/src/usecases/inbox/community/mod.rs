//! The public side of a workspace (`inbox.community.*`, `inbox.public.label`): what each comment
//! is, the complaints and who answers for them, a crisis at one of three levels, the answers the
//! business keeps ready, and what no platform lets Jeeta do, kept as a list a person finishes on
//! a phone (pinning, blocking, commenting under others' posts).
//!
//! Who does what: whoever sits in the inbox reads and labels; Jeeta itself
//! only follows the workspace's written rules (`tick`: hiding what was labelled unwanted,
//! counting the negative voices, stopping the posts, telling the managers). A person alone ends
//! a complaint or a crisis and approves a crisis statement's words.
//!
//! Nothing here logs a comment's text, an author or a contact.

mod report;
pub(crate) mod tick;
pub(crate) mod work;

pub use work::{CommunityTask, CommunityWork};

pub use report::{KindTimes, Report, ReportInput, TopicCount, report};

use std::collections::{BTreeMap, BTreeSet};

use jt_inbox::{CommentLabel, ConversationId, Moderation, PersonId, PublicItem, PublicItemId};
use jt_ledger::Actor;
use jt_strategy::LaneKind;
use jt_tenancy::{Permission, UserId};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::record;
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::ports::community::*;
use crate::ports::inbox::MAX_INBOX_PAGE;
use crate::ports::{TenantRepos, WorkspacePolicy};
use crate::usecases::studio::control::{self, BrakeInput};
use crate::usecases::studio::permissions::for_use_case;
use crate::usecases::{Deps, invalid};

/// The situations an answer is kept ready for.
pub const SITUATIONS: &[&str] = &[
    "praise",
    "question",
    "price",
    "complaint",
    "abuse",
    "sale",
    "after_hours",
    "crisis_product",
    "crisis_post",
    "crisis_account",
    "other",
];
/// The situations a statement is written for before anything happens.
pub const CRISIS_SITUATIONS: &[&str] = &["crisis_product", "crisis_post", "crisis_account"];
/// The jobs left to a person's phone.
pub const HAND_JOBS: &[&str] = &["pin", "block", "engage", "hide", "reply", "other"];
/// What someone can look at ([`check`]).
pub const CHECKS: &[&str] = &[
    "comments",
    "reviews",
    "crisis",
    "engage",
    "loyal",
    "follow_up",
];

/// How soon a complaint is first answered.
pub const CASE_DUE: Duration = Duration::hours(2);
/// How soon a crisis's lessons are written once it is over.
pub const REVIEW_DUE: Duration = Duration::hours(48);
/// How long a proposed comment under someone else's post is worth making.
pub const ENGAGE_FOR: Duration = Duration::days(2);
/// How far back open work is read with what ended recently.
const RECENT: Duration = Duration::days(30);
/// The days a normal day's negative voices are counted from.
const BASELINE_DAYS: i64 = 14;
/// How many times a normal day a spike is.
const SPIKE: u32 = 3;
/// The most labels of one call.
pub const MAX_LABELS: usize = 100;
/// The most records read of one kind.
const MAX_RECORDS: u32 = 500;

const MAX_WORDS: usize = 200;
const MAX_PEOPLE: usize = 500;
const MAX_REPLIES: usize = 60;
const MAX_PLACES: usize = 20;
const MAX_LINE: usize = 200;
/// A record's key holds its address.
pub(crate) const MAX_URL: usize = 500;
const MAX_TEXT: usize = 1_000;
const MAX_NOTE: usize = 2_000;

/// The endings of a bare address: `example.com` is a link, `15.000` or `vs.` is not.
const LINK_ENDINGS: &[&str] = &[
    "com", "net", "org", "co", "io", "me", "ly", "ru", "xyz", "shop", "info", "biz", "link",
    "site", "online", "top", "club", "app", "store", "live", "vip", "cc", "gg", "tr", "ai", "dev",
];

// ---------------------------------------------------------------------------------------------
// The guard
// ---------------------------------------------------------------------------------------------

/// Whether `text` carries an address of a page.
fn has_link(text: &str) -> bool {
    text.to_lowercase().split_whitespace().any(|word| {
        if word.contains("://") || word.starts_with("www.") {
            return true;
        }
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        let host = word.split('/').next().unwrap_or(word);
        !word.contains('@')
            && host.rsplit_once('.').is_some_and(|(name, end)| {
                LINK_ENDINGS.contains(&end) && name.chars().any(|c| c.is_alphabetic())
            })
    })
}

/// What `guard` reads a new comment of `person` as; `None` when none of its rules knows it.
fn guarded(guard: &Guard, text: &str, person: PersonId) -> Option<CommentLabel> {
    if guard.people.iter().any(|p| p.person_id == person) || (guard.links && has_link(text)) {
        return Some(CommentLabel::Spam);
    }
    let folded = jt_studio::fold(text);
    guard
        .words
        .iter()
        .any(|w| super::comment_rules::carries(&folded, w))
        .then_some(CommentLabel::Abuse)
}

/// The label the workspace's own rules give a comment as it arrives.
pub(crate) async fn guard_label(
    r: &mut dyn TenantRepos,
    text: &str,
    person: PersonId,
) -> Result<Option<CommentLabel>, AppError> {
    let policy = r.workspace_policy().read().await?;
    Ok(guarded(&policy.inbox.community.guard, text, person))
}

// ---------------------------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------------------------

/// The negative voices now and on a normal day, and the crisis level they make.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Signals {
    /// Different people or places with a complaint or an insult in the last 24 hours.
    pub now: u32,
    /// The same over the 14 days before.
    pub before: u32,
    /// The level the workspace's plan gives them, 0 when none.
    pub level: u8,
}

/// The level of `now` voices in a day where the 14 days before had `before`.
fn level_of(now: u32, before: u32, thresholds: [u32; 3]) -> u8 {
    if now * BASELINE_DAYS as u32 <= before * SPIKE {
        return 0;
    }
    thresholds.iter().filter(|t| now >= **t).count() as u8
}

/// The negative voices of the workspace: comments labelled a complaint or abuse, complaints
/// opened by hand, and bad reviews; one per conversation. Those a finished crisis was counted
/// from never open the next one.
async fn signals(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
    plan: &CrisisPlan,
) -> Result<Signals, AppError> {
    let since = now - Duration::days(BASELINE_DAYS + 1);
    let mut voices: Vec<(String, OffsetDateTime)> = Vec::new();
    for item in r.public_items().since(since, MAX_INBOX_PAGE).await? {
        if item.label.is_some_and(CommentLabel::negative) {
            voices.push((item.conversation_id.to_string(), item.created_at));
        }
    }
    for case in r
        .community()
        .list(RecordKind::Case, since, MAX_RECORDS)
        .await?
    {
        if case.data.item_id.is_none() && case.opened_at >= since {
            let who = case
                .conversation_id
                .map_or_else(|| case.id.to_string(), |c| c.to_string());
            voices.push((who, case.opened_at));
        }
    }
    for seen in r
        .community()
        .list(RecordKind::Outside, since, MAX_RECORDS)
        .await?
    {
        if seen.opened_at >= since
            && (seen.data.label.is_some_and(CommentLabel::negative)
                || seen.data.rating.is_some_and(|stars| stars <= 2))
        {
            voices.push((seen.id.to_string(), seen.opened_at));
        }
    }
    let ended = r
        .community()
        .list(RecordKind::Crisis, since, MAX_RECORDS)
        .await?
        .into_iter()
        .filter_map(|c| c.closed_at)
        .max();
    let day = now - Duration::DAY;
    let from = ended.map_or(day, |at| at.max(day));
    let recent: BTreeSet<&String> = voices
        .iter()
        .filter(|(_, at)| *at >= from)
        .map(|(who, _)| who)
        .collect();
    let before = voices.iter().filter(|(_, at)| *at < day).count();
    let (now, before) = (
        u32::try_from(recent.len()).unwrap_or(u32::MAX),
        u32::try_from(before).unwrap_or(u32::MAX),
    );
    Ok(Signals {
        now,
        before,
        level: level_of(now, before, plan.thresholds),
    })
}

/// What the workspace has not prepared yet, as stable keys the screens word.
pub fn gaps(s: &CommunitySettings) -> Vec<&'static str> {
    let has = |situation: &str| s.replies.iter().any(|a| a.situation == situation);
    let mut out = Vec::new();
    if s.replies.len() < 10 || !["praise", "complaint", "abuse"].iter().all(|k| has(k)) {
        out.push("replies");
    }
    if !CRISIS_SITUATIONS.iter().all(|k| has(k)) {
        out.push("crisis_statements");
    }
    if s.guard.rule.is_empty() {
        out.push("guard_rule");
    }
    if s.replies
        .iter()
        .any(|a| CRISIS_SITUATIONS.contains(&a.situation.as_str()) && !a.approved)
    {
        out.push("approve_statements");
    }
    if s.crisis.decides.is_none() || s.crisis.backup.is_none() {
        out.push("deciders");
    }
    if s.recovery.is_empty() {
        out.push("recovery");
    }
    out
}

/// The gaps an agent that manages the inbox fills by itself; the others need a person.
const AGENT_GAPS: &[&str] = &["replies", "crisis_statements", "guard_rule"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CommunityOut {
    pub settings: CommunitySettings,
    /// What is not prepared yet ([`gaps`]).
    pub gaps: Vec<&'static str>,
    /// Open complaints, then those that ended in the last 30 days.
    pub cases: Vec<CommunityRecord>,
    pub crises: Vec<CommunityRecord>,
    /// The jobs to finish on a phone.
    pub hands: Vec<CommunityRecord>,
    pub outside: Vec<CommunityRecord>,
    /// When each thing was last looked at.
    pub checks: BTreeMap<String, String>,
    /// Visible comments of the last week nobody has labelled.
    pub unlabelled: usize,
    pub signals: Signals,
    /// Whether some message line has working hours: without them nobody writes outside them, and
    /// the text for it (`settings.away`) never goes.
    pub hours_set: bool,
}

fn open_first(mut rows: Vec<CommunityRecord>) -> Vec<CommunityRecord> {
    rows.sort_by_key(|c| (c.closed_at.is_some(), std::cmp::Reverse(c.opened_at)));
    rows
}

/// The visible comments of the last week nobody has labelled.
async fn unlabelled(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
) -> Result<Vec<PublicItem>, AppError> {
    Ok(r.public_items()
        .since(now - Duration::days(7), MAX_INBOX_PAGE)
        .await?
        .into_iter()
        .filter(|i| i.label.is_none() && i.moderation == Moderation::Visible)
        .collect())
}

/// When each thing was last looked at.
async fn last_checks(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
) -> Result<BTreeMap<String, OffsetDateTime>, AppError> {
    let mut out: BTreeMap<String, OffsetDateTime> = BTreeMap::new();
    for row in r
        .community()
        .list(RecordKind::Check, now - Duration::days(3), MAX_RECORDS)
        .await?
    {
        if let Some(what) = row.data.job {
            let at = out.entry(what).or_insert(row.opened_at);
            *at = (*at).max(row.opened_at);
        }
    }
    Ok(out)
}

/// Whether a live message line of the workspace has working hours.
async fn hours_set(r: &mut dyn TenantRepos) -> Result<bool, AppError> {
    Ok(r.capabilities()
        .list(crate::ports::CapabilityFilter::default())
        .await?
        .iter()
        .any(|c| {
            c.status != jt_capability::StoredStatus::Retired
                && jt_knowledge::AUTO_REPLY_KINDS.contains(&c.kind_key.as_str())
                && c.policy.active_hours.is_some()
        }))
}

/// `inbox.community.get`: everything above, in one read.
pub async fn get(deps: &Deps, ctx: &Ctx) -> Result<CommunityOut, AppError> {
    ctx.require_any(&[Permission::InboxWork, Permission::InboxManage])?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let settings = r.workspace_policy().read().await?.inbox.community;
    let since = ctx.now - RECENT;
    let mut read = Vec::new();
    for kind in [
        RecordKind::Case,
        RecordKind::Crisis,
        RecordKind::Hand,
        RecordKind::Outside,
    ] {
        read.push(open_first(r.community().list(kind, since, 200).await?));
    }
    let [cases, crises, hands, outside]: [Vec<CommunityRecord>; 4] =
        read.try_into().expect("four kinds were read");
    let checks = last_checks(r.as_mut(), ctx.now)
        .await?
        .into_iter()
        .map(|(what, at)| {
            at.format(&time::format_description::well_known::Rfc3339)
                .map(|at| (what, at))
                .map_err(|_| AppError::internal("cannot write a time"))
        })
        .collect::<Result<_, _>>()?;
    Ok(CommunityOut {
        gaps: gaps(&settings),
        unlabelled: unlabelled(r.as_mut(), ctx.now).await?.len(),
        signals: signals(r.as_mut(), ctx.now, &settings.crisis).await?,
        hours_set: hours_set(r.as_mut()).await?,
        settings,
        cases,
        crises,
        hands,
        outside,
        checks,
    })
}

// ---------------------------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------------------------

/// The parts to replace; a part left out stays, and so does a field left out of `guard`, `crisis`
/// or `away` (`merged`).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SetInput {
    pub guard: Option<Map<String, Value>>,
    pub replies: Option<Vec<SavedReply>>,
    pub crisis: Option<Map<String, Value>>,
    pub away: Option<Map<String, Value>>,
    pub review_places: Option<Vec<ReviewPlace>>,
    pub recovery: Option<Vec<RecoveryContact>>,
    pub engage_per_day: Option<u8>,
    pub follow_up_days: Option<u8>,
    pub mail: Option<bool>,
}

fn trimmed(field: &str, text: &str, min: usize, max: usize) -> Result<String, AppError> {
    let text = text.trim().to_owned();
    let n = text.chars().count();
    if n < min || n > max {
        return Err(invalid(field, &format!("{min} to {max} characters")));
    }
    Ok(text)
}

fn address(field: &str, url: &str) -> Result<String, AppError> {
    let url = trimmed(field, url, 1, MAX_URL)?;
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err(invalid(field, "a web address"));
    }
    Ok(url)
}

fn contact(field: &str, c: Contact) -> Result<Contact, AppError> {
    Ok(Contact {
        name: trimmed(field, &c.name, 1, 100)?,
        phone: trimmed(field, &c.phone, 0, 40)?,
    })
}

/// `current` with the fields given in `part`; the others stay.
fn merged<T: Serialize + DeserializeOwned>(
    field: &str,
    current: &T,
    part: Map<String, Value>,
) -> Result<T, AppError> {
    let mut whole = serde_json::to_value(current)?;
    if let Value::Object(fields) = &mut whole {
        fields.extend(part);
    }
    serde_json::from_value(whole).map_err(|e| invalid(field, &e.to_string()))
}

fn cleaned_guard(g: Guard) -> Result<Guard, AppError> {
    let words: BTreeSet<String> = g
        .words
        .iter()
        .map(|w| jt_studio::fold(w))
        .filter(|w| !w.is_empty())
        .collect();
    if words.len() > MAX_WORDS || words.iter().any(|w| w.chars().count() > 60) {
        return Err(invalid("guard.words", "at most 200 words or phrases"));
    }
    let mut people: Vec<BlockedPerson> = Vec::new();
    for p in g.people {
        if !people.iter().any(|x| x.person_id == p.person_id) {
            people.push(BlockedPerson {
                person_id: p.person_id,
                reason: trimmed("guard.people", &p.reason, 0, MAX_LINE)?,
            });
        }
    }
    if people.len() > MAX_PEOPLE {
        return Err(invalid("guard.people", "at most 500 people"));
    }
    Ok(Guard {
        words: words.into_iter().collect(),
        people,
        rule: trimmed("guard.rule", &g.rule, 0, MAX_TEXT)?,
        ..g
    })
}

/// The answers as written. A crisis statement counts as approved only when a person says so, or
/// when these very words were approved before: an agent that rewords one asks again.
fn cleaned_replies(
    replies: Vec<SavedReply>,
    before: &[SavedReply],
    by_person: bool,
) -> Result<Vec<SavedReply>, AppError> {
    if replies.len() > MAX_REPLIES {
        return Err(invalid("replies", "at most 60 answers"));
    }
    let mut out: Vec<SavedReply> = Vec::with_capacity(replies.len());
    for a in replies {
        let key = trimmed("replies.key", &a.key, 1, 60)?;
        if out.iter().any(|o| o.key == key) {
            return Err(invalid("replies.key", "used twice"));
        }
        if !SITUATIONS.contains(&a.situation.as_str()) {
            return Err(invalid("replies.situation", "an unknown situation"));
        }
        let text = trimmed("replies.text", &a.text, 1, MAX_TEXT)?;
        let stood = before
            .iter()
            .any(|b| b.key == key && b.text == text && b.situation == a.situation && b.approved);
        out.push(SavedReply {
            approved: CRISIS_SITUATIONS.contains(&a.situation.as_str())
                && a.approved
                && (by_person || stood),
            key,
            situation: a.situation,
            text,
        });
    }
    Ok(out)
}

fn cleaned_crisis(plan: CrisisPlan) -> Result<CrisisPlan, AppError> {
    let [a, b, c] = plan.thresholds;
    if a == 0 || a >= b || b >= c || c > 10_000 {
        return Err(invalid("crisis.thresholds", "three rising numbers"));
    }
    if plan.stop_posts_from > 3 {
        return Err(invalid("crisis.stop_posts_from", "0 to 3"));
    }
    Ok(CrisisPlan {
        decides: plan
            .decides
            .map(|p| contact("crisis.decides", p))
            .transpose()?,
        backup: plan
            .backup
            .map(|p| contact("crisis.backup", p))
            .transpose()?,
        ..plan
    })
}

fn applied(
    mut s: CommunitySettings,
    input: SetInput,
    by_person: bool,
) -> Result<CommunitySettings, AppError> {
    if let Some(g) = input.guard {
        s.guard = cleaned_guard(merged("guard", &s.guard, g)?)?;
    }
    if let Some(replies) = input.replies {
        s.replies = cleaned_replies(replies, &s.replies, by_person)?;
    }
    if let Some(plan) = input.crisis {
        s.crisis = cleaned_crisis(merged("crisis", &s.crisis, plan)?)?;
    }
    if let Some(away) = input.away {
        let away = merged("away", &s.away, away)?;
        s.away = Away {
            text: trimmed("away.text", &away.text, usize::from(away.on), MAX_TEXT)?,
            on: away.on,
        };
    }
    if let Some(places) = input.review_places {
        if places.len() > MAX_PLACES {
            return Err(invalid("review_places", "at most 20 places"));
        }
        s.review_places = places
            .into_iter()
            .map(|p| {
                Ok(ReviewPlace {
                    platform: trimmed("review_places.platform", &p.platform, 1, 60)?,
                    url: address("review_places.url", &p.url)?,
                })
            })
            .collect::<Result<_, AppError>>()?;
    }
    if let Some(recovery) = input.recovery {
        if recovery.len() > MAX_PLACES {
            return Err(invalid("recovery", "at most 20 accounts"));
        }
        s.recovery = recovery
            .into_iter()
            .map(|c| {
                Ok(RecoveryContact {
                    platform: trimmed("recovery.platform", &c.platform, 1, 60)?,
                    backup: trimmed("recovery.backup", &c.backup, 0, 100)?,
                    note: trimmed("recovery.note", &c.note, 0, MAX_LINE)?,
                    two_step: c.two_step,
                })
            })
            .collect::<Result<_, AppError>>()?;
    }
    if let Some(n) = input.engage_per_day {
        if n > 20 {
            return Err(invalid("engage_per_day", "0 to 20"));
        }
        s.engage_per_day = n;
    }
    if let Some(n) = input.follow_up_days {
        if n > 7 {
            return Err(invalid("follow_up_days", "0 to 7"));
        }
        s.follow_up_days = n;
    }
    if let Some(mail) = input.mail {
        s.mail = mail;
    }
    Ok(s)
}

/// `inbox.community.set`: replaces the parts given.
pub async fn set(deps: &Deps, ctx: &Ctx, input: SetInput) -> Result<CommunityOut, AppError> {
    ctx.require(Permission::InboxManage)?;
    {
        let mut r = deps.uow.tenant(ctx.workspace_id).await?;
        let mut policy = r.workspace_policy().get().await?;
        let by_person = matches!(ctx.actor, Actor::Human { .. });
        policy.inbox.community = applied(policy.inbox.community, input, by_person)?;
        let s = &policy.inbox.community;
        let payload = json!({
            "replies": s.replies.len(),
            "words": s.guard.words.len(),
            "people": s.guard.people.len(),
            "thresholds": s.crisis.thresholds,
            "stop_posts_from": s.crisis.stop_posts_from,
            "away": s.away.on,
        });
        r.workspace_policy().set(policy, ctx.now).await?;
        record(
            r.as_mut(),
            ctx,
            "inbox.community.set",
            "workspace",
            ctx.workspace_id,
            payload,
        )
        .await?;
        r.commit().await?;
    }
    get(deps, ctx).await
}

// ---------------------------------------------------------------------------------------------
// Labels
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Labelled {
    pub item_id: PublicItemId,
    pub label: CommentLabel,
    /// What it is about, in a word or two ("kargo", "fiyat"): complaints are counted by it.
    #[serde(default)]
    pub topic: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LabelInput {
    pub labels: Vec<Labelled>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LabelOut {
    pub items: Vec<PublicItem>,
    /// The complaints these labels opened.
    pub cases: Vec<CommunityRecord>,
}

fn topic_of(topic: Option<String>) -> Result<Option<String>, AppError> {
    topic
        .filter(|t| !t.trim().is_empty())
        .map(|t| trimmed("topic", &t, 1, jt_inbox::public::MAX_TOPIC_CHARS))
        .transpose()
}

/// The first `max` characters of `text`, on one line.
fn cut(text: &str, max: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max {
        return line;
    }
    let mut out: String = line.chars().take(max - 1).collect();
    out.push('…');
    out
}

/// Opens a complaint of `conversation`, or answers the open one it has already.
async fn open_case(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    person_id: Option<PersonId>,
    conversation_id: Option<ConversationId>,
    data: RecordData,
) -> Result<(CommunityRecord, bool), AppError> {
    if let Some(conversation) = conversation_id
        && let Some(mut open) = r
            .community()
            .list(RecordKind::Case, ctx.now, MAX_RECORDS)
            .await?
            .into_iter()
            .find(|c| c.closed_at.is_none() && c.conversation_id == Some(conversation))
    {
        if open.data.topic.is_none() && data.topic.is_some() {
            open.data.topic = data.topic;
            open.updated_at = ctx.now;
            r.community().update(&open).await?;
        }
        return Ok((open, false));
    }
    let row = CommunityRecord {
        id: deps.ids.uuid(),
        kind: RecordKind::Case,
        key: None,
        person_id,
        conversation_id,
        data,
        opened_at: ctx.now,
        due_at: Some(ctx.now + CASE_DUE),
        closed_at: None,
        updated_at: ctx.now,
    };
    r.community().insert(&row).await?;
    record(
        r,
        ctx,
        "inbox.community.opened",
        "community_record",
        row.id,
        json!({"kind": "case"}),
    )
    .await?;
    Ok((row, true))
}

/// `inbox.public.label`: says what each comment is. A complaint opens a case; spam and abuse are
/// hidden within a minute (`tick`).
pub async fn label(deps: &Deps, ctx: &Ctx, input: LabelInput) -> Result<LabelOut, AppError> {
    ctx.require(Permission::InboxWork)?;
    if input.labels.is_empty() || input.labels.len() > MAX_LABELS {
        return Err(invalid("labels", "1 to 100 labels"));
    }
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    r.people().lock_workspace().await?;
    let mut out = LabelOut {
        items: Vec::new(),
        cases: Vec::new(),
    };
    for l in input.labels {
        let mut item = r
            .public_items()
            .lock(l.item_id)
            .await?
            .ok_or_else(|| AppError::not_found("no such comment"))?;
        let topic = topic_of(l.topic)?;
        let was = item.label;
        item.label = Some(l.label);
        item.topic = topic.clone();
        item.updated_at = ctx.now;
        r.public_items().update(item.clone()).await?;
        if l.label == CommentLabel::Complaint && was != Some(CommentLabel::Complaint) {
            let person = r
                .conversations()
                .get(item.conversation_id)
                .await?
                .map(|c| c.person_id);
            let text = r
                .messages()
                .get(item.message_id)
                .await?
                .map(|m| m.body)
                .unwrap_or_default();
            let data = RecordData {
                title: cut(&text, 80),
                topic,
                item_id: Some(item.id),
                ..RecordData::default()
            };
            let (case, new) = open_case(
                deps,
                ctx,
                r.as_mut(),
                person,
                Some(item.conversation_id),
                data,
            )
            .await?;
            if new {
                out.cases.push(case);
            }
        }
        out.items.push(item);
    }
    record(
        r.as_mut(),
        ctx,
        "inbox.public.labelled",
        "workspace",
        ctx.workspace_id,
        json!({"items": out.items.iter().map(|i| json!({"item_id": i.id, "label": i.label})).collect::<Vec<_>>()}),
    )
    .await?;
    r.commit().await?;
    Ok(out)
}

/// What a person says of a comment they show again: no rule hides it a second time.
pub(crate) fn shown_again(item: &mut PublicItem) {
    if item.label.is_some_and(CommentLabel::unwanted) {
        item.label = Some(CommentLabel::Other);
    }
}

// ---------------------------------------------------------------------------------------------
// Opening
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenInput {
    /// `case`, `crisis`, `hand` or `outside`.
    pub kind: RecordKind,
    /// What happened, or what is to be done, in one line.
    pub title: String,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub topic: Option<String>,
    #[serde(default)]
    pub conversation_id: Option<ConversationId>,
    #[serde(default)]
    pub person_id: Option<PersonId>,
    /// A hand job's kind ([`HAND_JOBS`]).
    #[serde(default)]
    pub job: Option<String>,
    #[serde(default)]
    pub platform: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub rating: Option<u8>,
    #[serde(default)]
    pub label: Option<CommentLabel>,
    /// The words to post, for a job that posts some.
    #[serde(default)]
    pub reply: Option<String>,
    /// A crisis's level, 1 to 3.
    #[serde(default)]
    pub level: Option<u8>,
}

fn optional(field: &str, text: Option<String>, max: usize) -> Result<Option<String>, AppError> {
    text.map(|t| trimmed(field, &t, 0, max))
        .transpose()
        .map(|t| t.filter(|t| !t.is_empty()))
}

/// The open crisis, if there is one.
async fn open_crisis(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
) -> Result<Option<CommunityRecord>, AppError> {
    Ok(r.community()
        .list(RecordKind::Crisis, now, MAX_RECORDS)
        .await?
        .into_iter()
        .find(|c| c.closed_at.is_none()))
}

/// Puts `row`, a crisis at `level`, on the books: new, or the open one raised to it. `None` when
/// the open one is at that level or above already.
async fn put_crisis(
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    row: CommunityRecord,
    level: u8,
) -> Result<Option<CommunityRecord>, AppError> {
    let row = match open_crisis(r, ctx.now).await? {
        Some(open) if open.data.level.unwrap_or(1) >= level => return Ok(None),
        Some(mut open) => {
            open.data.level = Some(level);
            open.data.signals = row.data.signals.or(open.data.signals);
            open.updated_at = ctx.now;
            r.community().update(&open).await?;
            open
        }
        None => {
            r.community().insert(&row).await?;
            row
        }
    };
    record(
        r,
        ctx,
        "inbox.community.crisis",
        "community_record",
        row.id,
        json!({"level": level, "signals": row.data.signals}),
    )
    .await?;
    Ok(Some(row))
}

/// Stops the posts for open crisis `id` when the plan says so at its level and nothing stopped
/// them yet: the organic lane's own brake, the one the calendar shows. The plan is the
/// workspace's standing order, so who opened the crisis needs no right to publish.
async fn stop_posts(deps: &Deps, ctx: &Ctx, id: Uuid) -> Result<(), AppError> {
    let revision = {
        let mut r = deps.uow.tenant(ctx.workspace_id).await?;
        let plan = r.workspace_policy().read().await?.inbox.community.crisis;
        let Some(row) = r.community().lock(id).await? else {
            return Ok(());
        };
        if row.closed_at.is_some()
            || row.data.posts_stopped
            || plan.stop_posts_from == 0
            || row.data.level.unwrap_or(1) < plan.stop_posts_from
        {
            return Ok(());
        }
        let control = r.studio_control().lock_control().await?;
        if control.is_braked(LaneKind::Organic) {
            return Ok(());
        }
        control.revision
    };
    let mut allowed = ctx.clone();
    allowed
        .permissions
        .extend(for_use_case("studio.brake").iter().copied());
    control::brake(
        deps,
        &allowed,
        BrakeInput {
            engaged: true,
            lane: Some(LaneKind::Organic),
            expected_revision: revision,
        },
    )
    .await?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    if let Some(mut row) = r.community().lock(id).await? {
        row.data.posts_stopped = true;
        row.updated_at = ctx.now;
        r.community().update(&row).await?;
        r.commit().await?;
    }
    Ok(())
}

/// `inbox.community.open`: a complaint that came by phone or message, a crisis, a job for a
/// person's phone, or a comment or review read where Jeeta has no connection.
pub async fn open(deps: &Deps, ctx: &Ctx, input: OpenInput) -> Result<CommunityRecord, AppError> {
    open_once(deps, ctx, input, None).await
}

/// [`open`], where a job or a comment read elsewhere is one record per `key` when one is given
/// (else per address).
pub(crate) async fn open_once(
    deps: &Deps,
    ctx: &Ctx,
    input: OpenInput,
    key: Option<String>,
) -> Result<CommunityRecord, AppError> {
    ctx.require(Permission::InboxWork)?;
    if input.job.is_some() != (input.kind == RecordKind::Hand) {
        return Err(invalid("job", "given for a hand job, and only for one"));
    }
    if input
        .job
        .as_deref()
        .is_some_and(|j| !HAND_JOBS.contains(&j))
    {
        return Err(invalid("job", "an unknown job"));
    }
    if input.level.is_some_and(|l| !(1..=3).contains(&l)) {
        return Err(invalid("level", "1 to 3"));
    }
    if input.rating.is_some_and(|s| !(1..=5).contains(&s)) {
        return Err(invalid("rating", "1 to 5"));
    }
    let data = RecordData {
        title: trimmed("title", &input.title, 1, MAX_LINE)?,
        note: optional("note", input.note, MAX_NOTE)?,
        topic: topic_of(input.topic)?,
        job: input.job,
        platform: optional("platform", input.platform, 60)?,
        author: optional("author", input.author, 100)?,
        url: input.url.map(|u| address("url", &u)).transpose()?,
        rating: input.rating,
        label: input.label,
        reply: optional("reply", input.reply, MAX_TEXT)?,
        level: (input.kind == RecordKind::Crisis).then(|| input.level.unwrap_or(1)),
        ..RecordData::default()
    };
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    r.people().lock_workspace().await?;
    let person = match input.conversation_id {
        Some(id) => Some(
            r.conversations()
                .get(id)
                .await?
                .ok_or_else(|| AppError::not_found("no such conversation"))?
                .person_id,
        ),
        None => match input.person_id {
            Some(id) => Some(
                r.people()
                    .get(id)
                    .await?
                    .ok_or_else(|| AppError::not_found("no such person"))?
                    .id,
            ),
            None => None,
        },
    };
    let row = CommunityRecord {
        id: deps.ids.uuid(),
        kind: input.kind,
        // The same comment read twice outside is one record; so is one post proposed twice. A
        // module's own record stands for itself: its address may be that of the post, with many
        // comments under it.
        key: matches!(input.kind, RecordKind::Outside | RecordKind::Hand)
            .then(|| {
                key.or_else(|| {
                    data.url.as_ref().map(|u| {
                        format!(
                            "{}{u}",
                            data.job
                                .as_deref()
                                .map_or(String::new(), |j| format!("{j}:"))
                        )
                    })
                })
            })
            .flatten(),
        person_id: person,
        conversation_id: input.conversation_id,
        opened_at: ctx.now,
        due_at: match (input.kind, data.job.as_deref()) {
            (RecordKind::Hand, Some("engage")) => Some(ctx.now + ENGAGE_FOR),
            _ => None,
        },
        closed_at: None,
        updated_at: ctx.now,
        data,
    };
    let row = match input.kind {
        RecordKind::Check => {
            return Err(invalid("kind", "a look is recorded with its own tool"));
        }
        RecordKind::Case => {
            open_case(
                deps,
                ctx,
                r.as_mut(),
                person,
                input.conversation_id,
                row.data,
            )
            .await?
            .0
        }
        RecordKind::Crisis => {
            let level = row.data.level.unwrap_or(1);
            match put_crisis(ctx, r.as_mut(), row, level).await? {
                Some(row) => row,
                None => open_crisis(r.as_mut(), ctx.now)
                    .await?
                    .ok_or_else(|| AppError::internal("the open crisis is gone"))?,
            }
        }
        RecordKind::Hand | RecordKind::Outside => {
            if !r.community().insert(&row).await? {
                let key = row.key.as_deref().unwrap_or_default();
                return r
                    .community()
                    .by_key(row.kind, key)
                    .await?
                    .ok_or_else(|| AppError::internal("the record with this key is gone"));
            }
            if row.data.job.as_deref() == Some("block")
                && let Some(person) = person
            {
                block(ctx, r.as_mut(), person, &row.data.title).await?;
            }
            record(
                r.as_mut(),
                ctx,
                "inbox.community.opened",
                "community_record",
                row.id,
                json!({"kind": row.kind, "job": row.data.job}),
            )
            .await?;
            row
        }
    };
    r.commit().await?;
    if row.kind == RecordKind::Crisis {
        stop_posts(deps, ctx, row.id).await?;
        return read(deps, ctx, row.id).await;
    }
    Ok(row)
}

/// Adds `person` to the people whose comments are hidden.
async fn block(
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    person: PersonId,
    reason: &str,
) -> Result<(), AppError> {
    let mut policy: WorkspacePolicy = r.workspace_policy().get().await?;
    let people = &mut policy.inbox.community.guard.people;
    if people.len() < MAX_PEOPLE && !people.iter().any(|p| p.person_id == person) {
        people.push(BlockedPerson {
            person_id: person,
            reason: cut(reason, MAX_LINE),
        });
        r.workspace_policy().set(policy, ctx.now).await?;
    }
    Ok(())
}

async fn read(deps: &Deps, ctx: &Ctx, id: Uuid) -> Result<CommunityRecord, AppError> {
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    r.community()
        .lock(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such record"))
}

// ---------------------------------------------------------------------------------------------
// Moving on
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Move {
    /// The calling person answers for it.
    Take,
    /// The customer was answered (outside: which also ends it).
    Replied,
    /// Writes its note.
    Note,
    /// Ends it, with how it ended.
    Close,
    /// Raises a crisis to a higher level.
    Raise,
    /// Writes what was learned from an ended crisis.
    Review,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateInput {
    pub action: Move,
    /// The note, the answer given or what was learned.
    #[serde(default)]
    pub text: Option<String>,
    /// How it ended.
    #[serde(default)]
    pub outcome: Option<String>,
    #[serde(default)]
    pub level: Option<u8>,
    /// With `close` of a crisis: lets the posts it stopped go out again.
    #[serde(default)]
    pub resume_posting: bool,
}

fn person_needed() -> AppError {
    AppError {
        code: ErrorCode::Forbidden,
        message: "a person decides this".into(),
        details: json!({"reason": "human_required"}),
    }
}

fn caller(ctx: &Ctx) -> Result<UserId, AppError> {
    match ctx.actor {
        Actor::Human { user_id } => Ok(user_id),
        _ => Err(person_needed()),
    }
}

/// `inbox.community.update`: takes, answers, notes, ends, raises or reviews record `id`. Only a
/// person ends a complaint or a crisis, and says how it ended.
pub async fn update(
    deps: &Deps,
    ctx: &Ctx,
    id: Uuid,
    input: UpdateInput,
) -> Result<CommunityRecord, AppError> {
    ctx.require(Permission::InboxWork)?;
    let text = optional("text", input.text, MAX_NOTE)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut row = r
        .community()
        .lock(id)
        .await?
        .filter(|c| c.kind != RecordKind::Check)
        .ok_or_else(|| AppError::not_found("no such record"))?;
    let ended = row.closed_at.is_some();
    if ended && !matches!(input.action, Move::Review | Move::Note) {
        return Err(AppError::conflict_with(
            "this record has ended",
            json!({"reason": "already_closed"}),
        ));
    }
    let mut resume = false;
    match input.action {
        Move::Take => row.data.owner = Some(caller(ctx)?),
        Move::Note => row.data.note = text,
        Move::Replied => {
            if row.kind == RecordKind::Crisis {
                return Err(invalid("action", "a crisis is ended, not answered"));
            }
            row.data.replied_at.get_or_insert(ctx.now);
            row.data.reply = text.or(row.data.reply);
            if row.kind != RecordKind::Case {
                row.closed_at = Some(ctx.now);
            }
        }
        Move::Close => {
            let outcome = optional("outcome", input.outcome, MAX_NOTE)?;
            if matches!(row.kind, RecordKind::Case | RecordKind::Crisis) {
                caller(ctx)?;
                if outcome.is_none() {
                    return Err(invalid("outcome", "how it ended"));
                }
            }
            resume =
                row.kind == RecordKind::Crisis && input.resume_posting && row.data.posts_stopped;
            if resume {
                ctx.require_any(for_use_case("studio.brake"))?;
            }
            row.data.outcome = outcome;
            row.closed_at = Some(ctx.now);
            row.due_at = (row.kind == RecordKind::Crisis).then(|| ctx.now + REVIEW_DUE);
        }
        Move::Raise => {
            let now = row.data.level.unwrap_or(1);
            if row.kind != RecordKind::Crisis {
                return Err(invalid("action", "only a crisis has levels"));
            }
            row.data.level = Some(
                input
                    .level
                    .filter(|l| *l > now && *l <= 3)
                    .ok_or_else(|| invalid("level", "a higher level, up to 3"))?,
            );
        }
        Move::Review => {
            if row.kind != RecordKind::Crisis || !ended {
                return Err(invalid("action", "only an ended crisis is reviewed"));
            }
            row.data.review =
                Some(text.ok_or_else(|| invalid("text", "what happened and what changes"))?);
        }
    }
    row.updated_at = ctx.now;
    r.community().update(&row).await?;
    record(
        r.as_mut(),
        ctx,
        "inbox.community.updated",
        "community_record",
        id,
        json!({"kind": row.kind, "action": input.action, "level": row.data.level}),
    )
    .await?;
    r.commit().await?;
    if input.action == Move::Raise {
        stop_posts(deps, ctx, id).await?;
        return read(deps, ctx, id).await;
    }
    if resume {
        let revision = {
            let mut r = deps.uow.tenant(ctx.workspace_id).await?;
            let control = r.studio_control().lock_control().await?;
            control
                .is_braked(LaneKind::Organic)
                .then_some(control.revision)
        };
        if let Some(expected_revision) = revision {
            control::brake(
                deps,
                ctx,
                BrakeInput {
                    engaged: false,
                    lane: Some(LaneKind::Organic),
                    expected_revision,
                },
            )
            .await?;
        }
    }
    Ok(row)
}

// ---------------------------------------------------------------------------------------------
// Looks
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckInput {
    /// One of [`CHECKS`].
    pub what: String,
    #[serde(default)]
    pub note: Option<String>,
    /// How many things the look found.
    #[serde(default)]
    pub found: Option<u32>,
    /// With `follow_up`: the conversation looked at.
    #[serde(default)]
    pub conversation_id: Option<ConversationId>,
}

/// The key of the one reminder a conversation gets for our last word at `at`.
fn follow_key(conversation: ConversationId, at: OffsetDateTime) -> String {
    format!("follow:{conversation}:{}", at.unix_timestamp())
}

/// The key of a month's look at the regular customers.
fn loyal_key(now: OffsetDateTime) -> String {
    format!("loyal:{}-{:02}", now.year(), u8::from(now.month()))
}

/// `inbox.community.check`: someone looked at the comments, the reviews, a crisis, others' posts,
/// the regular customers or a customer who fell silent. What was found is recorded by its own
/// tool; this says that the look was taken, so the next one is asked for when it is due.
pub async fn check(deps: &Deps, ctx: &Ctx, input: CheckInput) -> Result<CommunityRecord, AppError> {
    ctx.require(Permission::InboxWork)?;
    if !CHECKS.contains(&input.what.as_str()) {
        return Err(invalid("what", "an unknown look"));
    }
    if input.conversation_id.is_some() != (input.what == "follow_up") {
        return Err(invalid(
            "conversation_id",
            "given for follow_up, and only for it",
        ));
    }
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut person_id = None;
    let key = match input.conversation_id {
        Some(id) => {
            let c = r
                .conversations()
                .get(id)
                .await?
                .ok_or_else(|| AppError::not_found("no such conversation"))?;
            person_id = Some(c.person_id);
            Some(follow_key(id, c.last_outbound_at.unwrap_or(c.created_at)))
        }
        None => (input.what == "loyal").then(|| loyal_key(ctx.now)),
    };
    let row = CommunityRecord {
        id: deps.ids.uuid(),
        kind: RecordKind::Check,
        key,
        person_id,
        conversation_id: input.conversation_id,
        data: RecordData {
            job: Some(input.what),
            note: optional("note", input.note, MAX_NOTE)?,
            found: input.found,
            ..RecordData::default()
        },
        opened_at: ctx.now,
        due_at: None,
        closed_at: Some(ctx.now),
        updated_at: ctx.now,
    };
    if !r.community().insert(&row).await? {
        return r
            .community()
            .by_key(RecordKind::Check, row.key.as_deref().unwrap_or_default())
            .await?
            .ok_or_else(|| AppError::internal("the look with this key is gone"));
    }
    r.commit().await?;
    Ok(row)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_is_an_address_and_a_price_is_not() {
        for link in [
            "bak https://a.b/c",
            "www.kazan",
            "takipci.shop hemen",
            "(ucuz-takipci.com/x)",
        ] {
            assert!(has_link(link), "{link}");
        }
        for plain in [
            "15.000 TL",
            "çok güzel...",
            "ali@ornek.com",
            "3.5 cm",
            "vs. vb.",
        ] {
            assert!(!has_link(plain), "{plain}");
        }
    }

    #[test]
    fn a_level_needs_both_the_number_and_a_spike() {
        let plan = [3, 8, 20];
        assert_eq!(level_of(2, 0, plan), 0);
        assert_eq!(level_of(3, 0, plan), 1);
        assert_eq!(level_of(8, 14, plan), 2);
        assert_eq!(level_of(25, 14, plan), 3);
        // Four a day is this business's normal.
        assert_eq!(level_of(5, 56, plan), 0);
        assert_eq!(level_of(13, 56, plan), 2);
    }

    #[test]
    fn an_agent_cannot_approve_a_crisis_statement() {
        let a = |text: &str, approved| SavedReply {
            key: "k".into(),
            situation: "crisis_post".into(),
            text: text.into(),
            approved,
        };
        let by_agent = cleaned_replies(vec![a("bir", true)], &[], false).unwrap();
        assert!(!by_agent[0].approved);
        let by_person = cleaned_replies(vec![a("bir", true)], &[], true).unwrap();
        assert!(by_person[0].approved);
        // Kept as it stands it stays approved; reworded it is asked again.
        assert!(cleaned_replies(vec![a("bir", true)], &by_person, false).unwrap()[0].approved);
        assert!(!cleaned_replies(vec![a("iki", true)], &by_person, false).unwrap()[0].approved);
    }
}

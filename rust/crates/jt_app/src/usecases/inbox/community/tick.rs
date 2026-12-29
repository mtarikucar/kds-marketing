//! What Jeeta does by itself each minute for the public side, always by the workspace's written
//! rules: hides comments labelled unwanted, sends a comment rule's text when the rule says so,
//! tells a customer who writes outside the working hours that the business is
//! closed, notes the first answer to a complaint, opens or raises a crisis when the negative voices
//! spike, stops the posts, and tells the managers. No text is composed here.

use jt_inbox::{AnswerState, CommentLabel, Moderation, PublicItem, SendIntent, Visibility};
use jt_tenancy::{Permission, WorkspaceId};
use time::{Duration, OffsetDateTime};

use super::*;
use crate::ports::inbox::{ConversationListing, ConversationOrder, ConversationQueue};
use crate::usecases::inbox::{autoreply, comment_rules, moderation, notices, replies};
use crate::usecases::modules;
use crate::usecases::studio::weekly_report::mail_all;

/// How long a comment the platform would not hide just now is tried again before a person is
/// asked to.
const HIDE_RETRY: Duration = Duration::minutes(30);
/// How far back unwanted comments are hidden.
const HIDE_WITHIN: Duration = Duration::days(7);
/// How long after a comment a rule's text still goes by itself; later it is the agents' to send.
const RULE_WITHIN: Duration = Duration::minutes(10);
/// How long after a customer wrote they are still told that the business is closed.
const AWAY_WITHIN: Duration = Duration::minutes(10);
/// The most complaints told by email in a day.
const MAX_TOLD: usize = 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Ticked {
    /// Things done.
    pub done: u64,
    /// Things that failed and are tried again.
    pub failed: u64,
}

/// One pass over `ws`.
pub(crate) async fn run_workspace(
    deps: &Deps,
    ws: WorkspaceId,
    now: OffsetDateTime,
) -> Result<Ticked, AppError> {
    let mut ctx = crate::usecases::flow::system_ctx(ws, now, "community");
    ctx.permissions.insert(Permission::InboxWork);
    let mut out = Ticked::default();
    let policy = {
        let mut r = deps.uow.tenant(ws).await?;
        if !modules::installed(r.as_mut(), "inbox").await?
            && !modules::installed(r.as_mut(), modules::REPLIES).await?
        {
            return Ok(out);
        }
        r.workspace_policy().read().await?
    };
    let settings = &policy.inbox.community;
    let mut count = |step: Result<u64, AppError>, what: &'static str| match step {
        Ok(n) => out.done += n,
        Err(e) => {
            out.failed += 1;
            tracing::warn!(workspace_id = %ws, step = what, code = e.code.as_str(), "a community step failed");
        }
    };
    if settings.guard.hide_labelled {
        count(hide_unwanted(deps, &ctx).await, "hide");
    }
    if policy
        .inbox
        .comment_rules
        .iter()
        .any(|r| r.active && r.auto)
    {
        count(
            send_rules(deps, &ctx, &policy.inbox.comment_rules).await,
            "rules",
        );
    }
    if settings.away.on && !settings.away.text.trim().is_empty() {
        count(tell_closed(deps, &ctx, &settings.away.text).await, "away");
    }
    count(settle(deps, &ctx).await, "settle");
    count(watch(deps, &ctx, settings).await, "watch");
    if settings.mail {
        count(tell(deps, &ctx).await, "tell");
    }
    Ok(out)
}

/// The hand job that says a person hides `item`.
fn hide_key(item: &PublicItem) -> String {
    format!("hide:{}", item.id)
}

async fn hide_unwanted(deps: &Deps, ctx: &Ctx) -> Result<u64, AppError> {
    let unwanted: Vec<PublicItem> = {
        let mut r = deps.uow.tenant(ctx.workspace_id).await?;
        let mut out = Vec::new();
        for item in r
            .public_items()
            .since(ctx.now - HIDE_WITHIN, MAX_INBOX_PAGE)
            .await?
        {
            if item.moderation == Moderation::Visible
                && item.label.is_some_and(CommentLabel::unwanted)
                && r.community()
                    .by_key(RecordKind::Hand, &hide_key(&item))
                    .await?
                    .is_none()
            {
                out.push(item);
            }
        }
        out
    };
    let mut done = 0;
    for item in unwanted {
        let Err(e) =
            moderation::hide(deps, ctx, item.id, moderation::HideInput { hidden: true }).await
        else {
            done += 1;
            continue;
        };
        // A refusal stands; an outage passes.
        if e.code != ErrorCode::Forbidden && ctx.now - item.updated_at < HIDE_RETRY {
            continue;
        }
        let mut r = deps.uow.tenant(ctx.workspace_id).await?;
        let person_id = r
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
        let row = CommunityRecord {
            id: deps.ids.uuid(),
            kind: RecordKind::Hand,
            key: Some(hide_key(&item)),
            person_id,
            conversation_id: Some(item.conversation_id),
            data: RecordData {
                title: cut(&text, MAX_LINE),
                job: Some("hide".into()),
                item_id: Some(item.id),
                ..RecordData::default()
            },
            opened_at: ctx.now,
            due_at: None,
            closed_at: None,
            updated_at: ctx.now,
        };
        if r.community().insert(&row).await? {
            r.commit().await?;
            done += 1;
        }
    }
    Ok(done)
}

/// Sends the texts of the rules that send by themselves, once per comment.
async fn send_rules(
    deps: &Deps,
    ctx: &Ctx,
    rules: &[crate::ports::CommentRule],
) -> Result<u64, AppError> {
    let due = {
        let mut r = deps.uow.tenant(ctx.workspace_id).await?;
        comment_rules::sent_by_itself(r.as_mut(), rules, ctx.now, RULE_WITHIN).await?
    };
    let mut done = 0;
    for d in due {
        let texts = [
            (Visibility::Private, Some(d.private_text)),
            (Visibility::Public, d.public_text),
        ];
        for (visibility, text) in texts {
            let Some(text) = text else { continue };
            let side = match visibility {
                Visibility::Private => "private",
                Visibility::Public => "public",
            };
            let input = replies::ReplyInput {
                text,
                intent: SendIntent::Reply,
                request_key: Some(format!("rule:{}:{side}", d.item_id)),
                subject: None,
                in_reply_to: None,
                references: vec![],
                cc: vec![],
                bcc: vec![],
                item_id: Some(d.item_id),
                visibility: Some(visibility),
                image: None,
                files: vec![],
            };
            match replies::reply(deps, ctx, d.conversation_id, input).await {
                Ok(_) => done += 1,
                // A fence said no: the comment stays with the agents.
                Err(e) if matches!(e.code, ErrorCode::Forbidden | ErrorCode::Validation) => break,
                Err(e) => return Err(e),
            }
        }
    }
    Ok(done)
}

/// Tells the customers who wrote just now, outside their line's working hours, that the business is
/// closed, in its own words ([`autoreply::away_line`]).
async fn tell_closed(deps: &Deps, ctx: &Ctx, text: &str) -> Result<u64, AppError> {
    let since = ctx.now - AWAY_WITHIN;
    let waiting = {
        let mut r = deps.uow.tenant(ctx.workspace_id).await?;
        let listing = ConversationListing {
            queue: ConversationQueue::Ours,
            kinds: Some(
                jt_knowledge::AUTO_REPLY_KINDS
                    .iter()
                    .map(|k| (*k).to_owned())
                    .collect(),
            ),
            order: ConversationOrder::Latest,
        };
        r.conversations()
            .page(&listing, None, MAX_INBOX_PAGE)
            .await?
    };
    let mut done = 0;
    for c in waiting {
        if c.last_inbound_at.is_some_and(|at| at >= since)
            && autoreply::away_line(deps, ctx, c.id, since, text).await?
        {
            done += 1;
        }
    }
    Ok(done)
}

/// When we first wrote in conversation `id` after `since`, or when a comment of it was answered on
/// the platform itself.
async fn first_answer(
    r: &mut dyn TenantRepos,
    id: jt_inbox::ConversationId,
    since: OffsetDateTime,
) -> Result<Option<OffsetDateTime>, AppError> {
    let sent = r
        .conversations()
        .get(id)
        .await?
        .and_then(|c| c.last_outbound_at)
        .filter(|at| *at > since);
    if sent.is_some() {
        return Ok(sent);
    }
    Ok(r.public_items()
        .for_conversation(id)
        .await?
        .into_iter()
        .filter(|i| matches!(i.answer, AnswerState::Answered { .. }) && i.updated_at > since)
        .map(|i| i.updated_at)
        .min())
}

/// Notes the first answer of each complaint, and ends the proposals nobody took in time.
async fn settle(deps: &Deps, ctx: &Ctx) -> Result<u64, AppError> {
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut done = 0;
    for mut case in r
        .community()
        .list(RecordKind::Case, ctx.now, MAX_RECORDS)
        .await?
    {
        let Some(id) = case
            .conversation_id
            .filter(|_| case.closed_at.is_none() && case.data.replied_at.is_none())
        else {
            continue;
        };
        let answered = first_answer(r.as_mut(), id, case.opened_at).await?;
        if answered.is_some() {
            case.data.replied_at = answered;
            case.updated_at = ctx.now;
            r.community().update(&case).await?;
            done += 1;
        }
    }
    for mut hand in r
        .community()
        .list(RecordKind::Hand, ctx.now, MAX_RECORDS)
        .await?
    {
        if hand.closed_at.is_none() && hand.due_at.is_some_and(|at| at <= ctx.now) {
            hand.data.outcome = Some("expired".into());
            hand.closed_at = Some(ctx.now);
            hand.updated_at = ctx.now;
            r.community().update(&hand).await?;
            done += 1;
        }
    }
    if done > 0 {
        r.commit().await?;
    }
    Ok(done)
}

/// Opens or raises a crisis when the voices call for one, and stops the posts where the plan says.
async fn watch(deps: &Deps, ctx: &Ctx, settings: &CommunitySettings) -> Result<u64, AppError> {
    let mut done = 0;
    let open = {
        let mut r = deps.uow.tenant(ctx.workspace_id).await?;
        let s = signals(r.as_mut(), ctx.now, &settings.crisis).await?;
        if s.level > 0 {
            let row = CommunityRecord {
                id: deps.ids.uuid(),
                kind: RecordKind::Crisis,
                key: None,
                person_id: None,
                conversation_id: None,
                data: RecordData {
                    title: format!("{} negative voices in the last 24 hours", s.now),
                    level: Some(s.level),
                    signals: Some(s.now),
                    ..RecordData::default()
                },
                opened_at: ctx.now,
                due_at: None,
                closed_at: None,
                updated_at: ctx.now,
            };
            r.people().lock_workspace().await?;
            if put_crisis(ctx, r.as_mut(), row, s.level).await?.is_some() {
                r.commit().await?;
                done += 1;
            }
        }
        let mut r = deps.uow.tenant(ctx.workspace_id).await?;
        open_crisis(r.as_mut(), ctx.now).await?
    };
    if let Some(open) = open {
        stop_posts(deps, ctx, open.id).await?;
    }
    Ok(done)
}

/// One email for the complaints and crises the managers were not told of yet. Each is marked told
/// before the email goes, and unmarked only when none can have gone out.
async fn tell(deps: &Deps, ctx: &Ctx) -> Result<u64, AppError> {
    if deps.apps.account_mailbox().is_none() {
        return Ok(0);
    }
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let day = ctx.now - Duration::DAY;
    let cases = r
        .community()
        .list(RecordKind::Case, day, MAX_RECORDS)
        .await?;
    let told_today = cases
        .iter()
        .filter(|c| c.opened_at >= day && c.data.told.is_some())
        .count();
    let mut news: Vec<CommunityRecord> = cases
        .into_iter()
        .filter(|c| c.closed_at.is_none() && c.opened_at >= day && c.data.told.is_none())
        .take(MAX_TOLD.saturating_sub(told_today))
        .collect();
    let crisis = open_crisis(r.as_mut(), ctx.now)
        .await?
        .filter(|c| c.data.told < c.data.level);
    if news.is_empty() && crisis.is_none() {
        return Ok(0);
    }
    let to = notices::recipients(r.as_mut()).await?;
    if to.is_empty() {
        return Ok(0);
    }
    let (subject, text) = words(deps, &news, crisis.as_ref());
    news.extend(crisis);
    let before: Vec<Option<u8>> = news.iter().map(|c| c.data.told).collect();
    for row in &mut news {
        row.data.told = row.data.level.or(Some(1));
        r.community().update(row).await?;
    }
    r.commit().await?;
    let about = format!("c{}", ctx.now.unix_timestamp());
    if mail_all(deps, ctx.workspace_id, to, (&subject, &text), &about).await {
        return Ok(1);
    }
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    for (row, told) in news.iter().zip(before) {
        if let Some(mut row) = r.community().lock(row.id).await? {
            row.data.told = told;
            r.community().update(&row).await?;
        }
    }
    r.commit().await?;
    Err(AppError::internal("the managers could not be told"))
}

fn words(
    deps: &Deps,
    cases: &[CommunityRecord],
    crisis: Option<&CommunityRecord>,
) -> (String, String) {
    let base = deps
        .apps
        .public_base_url()
        .map(|b| b.as_str().trim_end_matches('/').to_owned())
        .unwrap_or_default();
    let mut lines = Vec::new();
    if let Some(c) = crisis {
        lines.push(format!(
            "Crisis, level {}: {}",
            c.data.level.unwrap_or(1),
            c.data.title
        ));
        if let Some(note) = &c.data.note {
            lines.push(note.clone());
        }
        lines.push(String::new());
    }
    for c in cases {
        lines.push(format!(
            "Complaint: {}",
            c.data.topic.as_deref().unwrap_or(&c.data.title)
        ));
        if let Some(id) = c.conversation_id {
            lines.push(format!("{base}/inbox/{id}"));
        }
    }
    let subject = match (crisis, cases) {
        (Some(c), _) => format!("Crisis: level {}", c.data.level.unwrap_or(1)),
        (None, [_]) => "There is a new complaint".to_owned(),
        (None, many) => format!("There are {} new complaints", many.len()),
    };
    lines.push(String::new());
    lines.push(format!("All of them: {base}/replies"));
    lines
        .push("You can turn these emails off in the rules on the Comment replies page.".to_owned());
    (subject, lines.join("\n"))
}

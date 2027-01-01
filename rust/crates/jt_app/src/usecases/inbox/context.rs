//! Derived inbox queues and the compact context used before responding.
use crate::usecases::content;
use crate::{
    ctx::Ctx,
    error::AppError,
    ports::{
        TenantRepos,
        inbox::{ConversationListing, ConversationQueue, MergeRow, TaskQueue},
    },
    usecases::Deps,
};
use jt_inbox::*;
use jt_ledger::Actor;
use jt_tenancy::{Permission, UserId};
use serde::Serialize;
use serde_json::{Value, json};
use time::OffsetDateTime;

#[derive(Debug, Serialize)]
pub struct PendingOut {
    pub ours: Vec<Conversation>,
    pub reopen_questions: Vec<Conversation>,
    pub merges: Vec<MergeRow>,
    pub tasks_due: Vec<Task>,
    /// The owed comments of the caller's conversations in `ours` and
    /// `reopen_questions`, soonest deadline first (those without one last), then oldest.
    pub public_due: Vec<PublicDue>,
    /// The held replies waiting for a human (spec §3.7), oldest first: listed to human callers
    /// only, whoever holds the conversation.
    pub approvals: Vec<Approval>,
    /// Of `ours` and `approvals`, the direct conversations that take no answer now, each with the
    /// reason a reply would be refused with (`super::reply_state`).
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub closed: std::collections::BTreeMap<ConversationId, String>,
}

/// An owed public item (spec §3.11).
#[derive(Clone, Debug, Serialize)]
pub struct PublicDue {
    pub conversation_id: ConversationId,
    pub item_id: PublicItemId,
    pub channel: Channel,
    #[serde(with = "time::serde::rfc3339")]
    pub awaiting_since: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub deadline: Option<OffsetDateTime>,
}

/// A held reply (spec §3.11).
#[derive(Clone, Debug, Serialize)]
pub struct Approval {
    pub outbox_id: uuid::Uuid,
    pub conversation_id: ConversationId,
    pub item_id: Option<PublicItemId>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub deadline: Option<OffsetDateTime>,
    /// Why approving it would be refused now: it can only be discarded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked: Option<String>,
}
/// One of a person's recent conversations as the context shows it: the conversation and its
/// latest messages, each with its files.
#[derive(Debug, Serialize)]
pub struct RecentConversation {
    pub conversation: Conversation,
    pub messages: Vec<RecentMessage>,
}

/// A recent message as the context shows it: the message and its files, listed as
/// `inbox.messages.list` lists them (the same `AttachmentView`, the same indices
/// `inbox.message_media` takes).
#[derive(Debug, Serialize)]
pub struct RecentMessage {
    #[serde(flatten)]
    pub message: Message,
    pub attachments: Vec<super::attachments::AttachmentView>,
    /// As `inbox.messages.list` lists them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mail: Option<super::original::MailFields>,
}

impl std::ops::Deref for RecentMessage {
    type Target = Message;

    fn deref(&self) -> &Message {
        &self.message
    }
}
/// What the frame says for answering in this conversation: who the business is (from the
/// owner's cards once the knowledge base is seeded, design 2026-11-19 §4.12), the segments, and
/// the topics on this conversation's channel (never the owner's request or a closing topic).
#[derive(Debug, Serialize)]
pub struct StrategyGuidance {
    pub summary: jt_strategy::Identity,
    pub segments: Vec<jt_strategy::Segment>,
    pub hypotheses: Vec<jt_strategy::Hypothesis>,
}
#[derive(Debug, Serialize)]
pub struct ContextOut {
    pub status_labels: std::collections::BTreeMap<String, String>,
    pub status_label_overrides: std::collections::BTreeMap<String, String>,
    pub person: Person,
    pub journey: Option<Journey>,
    pub events: Vec<JourneyEvent>,
    pub open_tasks: Vec<Task>,
    pub recent_conversations: Vec<RecentConversation>,
    /// From the frame; none without one.
    pub strategy_guidance: Option<StrategyGuidance>,
    /// The conversation's own (`lost`, `human_held_for_agent`), then the knowledge base's
    /// (live; the frame's before the workspace is seeded).
    pub prohibitions: Vec<String>,
    /// The knowledge base the owner keeps (cards, rules, goals, the open notes, which bind at
    /// once): answered with or without a frame; none before the workspace is seeded.
    pub knowledge: Option<crate::usecases::knowledge::read::KnowledgeBrief>,
    /// The prospect this person was promoted from: why this business was chosen.
    pub prospect: Option<crate::usecases::prospects::ProspectSummary>,
    /// Whether an answer can go now, and what still works when it cannot, as
    /// `inbox.conversations.get` says it; absent for a comment conversation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply: Option<super::reply_state::ReplyState>,
    /// For a comment conversation (spec §6.8); absent for a direct one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub public: Option<PublicContext>,
}

/// The most items of its conversation a public context shows: the latest.
pub const CONTEXT_ITEMS: usize = 20;
/// The most items of one thread a public context shows.
pub const THREAD_ITEMS: u32 = 50;

/// What a public conversation's context adds (spec §6.8).
#[derive(Debug, Serialize)]
pub struct PublicContext {
    pub channel: Channel,
    /// What the surface allows (`jt_inbox::public::rules`): text bounds, the private reply and
    /// its window in seconds, one answer, the platform's review, moderation.
    pub rules: Value,
    /// Whether the agent's replies on the capability wait for a human (spec §3.7).
    pub approval_required: bool,
    /// What to do, in English, for the agent.
    pub hint: &'static str,
    /// The conversation's latest items ([`CONTEXT_ITEMS`]), oldest first.
    pub items: Vec<PublicItemContext>,
}

/// One item of a public context.
#[derive(Debug, Serialize)]
pub struct PublicItemContext {
    pub item: PublicItem,
    pub subject: Option<PublicSubject>,
    /// The thread the item is in, oldest first: `them` (this conversation's person), `other`
    /// (another author) and `us` (our answers).
    pub thread: Vec<ThreadEntry>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub private_reply_until: Option<OffsetDateTime>,
    /// Whether the item is owed an answer ([`PublicItem::awaiting`]).
    pub owed: bool,
}

/// One message of a public thread.
#[derive(Debug, Serialize)]
pub struct ThreadEntry {
    pub author: &'static str,
    pub text: String,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    pub external_id: Option<String>,
}

/// `rules` as a public context shows them.
pub(crate) fn rules_view(rules: &jt_inbox::public::PublicRules) -> Value {
    json!({
        "public": {"min": rules.public.min, "max": rules.public.max},
        "private": rules.private.map(|p| json!({
            "window_s": p.window.whole_seconds(), "max_chars": p.max_chars,
        })),
        "one_answer": rules.one_answer,
        "moderated": rules.moderated,
        "hide": rules.hide,
        "delete": rules.delete,
    })
}

/// The agent's hint on a public surface (spec §3.10).
const PUBLIC_HINT: &str = "Answer owed comments in public, briefly. When an item shows buying \
     intent, open a journey for the person, then answer privately. Hide abuse; mark what needs \
     no answer handled.";

/// The public part of `conversation`'s context; `None` for a direct conversation.
async fn public_context(
    r: &mut dyn TenantRepos,
    conversation: &Conversation,
) -> Result<Option<PublicContext>, AppError> {
    let Some(channel) = public_channel_for_kind(&conversation.kind_key) else {
        return Ok(None);
    };
    let rules = jt_inbox::public::rules(channel)
        .ok_or_else(|| AppError::internal("a public conversation without rules"))?;
    let cap = r
        .capabilities()
        .find(conversation.capability_id)
        .await?
        .ok_or_else(|| AppError::internal("a public conversation's capability is gone"))?;
    let mut items = r.public_items().for_conversation(conversation.id).await?;
    let latest = items.split_off(items.len().saturating_sub(CONTEXT_ITEMS));
    let mut out = Vec::with_capacity(latest.len());
    for item in latest {
        let subject = match item.subject_id {
            Some(id) => r.public_subjects().get(id).await?,
            None => None,
        };
        let mut thread = Vec::new();
        for entry in r
            .public_items()
            .thread(item.capability_id, &item.root_external_id, THREAD_ITEMS)
            .await?
        {
            if let Some(m) = r.messages().get(entry.message_id).await? {
                thread.push(ThreadEntry {
                    author: if entry.conversation_id == conversation.id {
                        "them"
                    } else {
                        "other"
                    },
                    text: m.body,
                    at: m.at,
                    external_id: Some(entry.external_id.clone()),
                });
            }
            let ours = match entry.answer {
                AnswerState::Answered {
                    by: AnsweredBy::Us,
                    message_id,
                    ..
                } => message_id,
                AnswerState::Pending { message_id } => Some(message_id),
                _ => None,
            };
            if let Some(id) = ours
                && let Some(m) = r.messages().get(id).await?
            {
                thread.push(ThreadEntry {
                    author: "us",
                    text: m.body,
                    at: m.at,
                    external_id: m.external_id,
                });
            }
        }
        thread.sort_by_key(|t| t.at);
        out.push(PublicItemContext {
            owed: item.awaiting(),
            private_reply_until: item.private_reply_until,
            subject,
            thread,
            item,
        });
    }
    Ok(Some(PublicContext {
        channel,
        rules: rules_view(&rules),
        approval_required: cap.policy.requires_human_approval,
        hint: PUBLIC_HINT,
        items: out,
    }))
}

/// The held replies of the workspace, oldest first (at most [`crate::ports::inbox::MAX_INBOX_PAGE`]).
pub(crate) async fn held_replies(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
) -> Result<Vec<crate::ports::inbox::OutboxRow>, AppError> {
    r.outbox()
        .list_pending(
            "held",
            now + time::Duration::days(1),
            crate::ports::inbox::MAX_INBOX_PAGE,
        )
        .await
}

pub(crate) fn visible(ctx: &Ctx, executor: Executor) -> bool {
    match (executor, &ctx.actor) {
        (Executor::Human { user_id: None }, _) => true,
        (Executor::Agent, Actor::Agent { .. }) => true,
        (
            Executor::Human {
                user_id: Some(assigned),
            },
            Actor::Human { user_id },
        ) => assigned == *user_id,
        _ => false,
    }
}

/// How the local parts (`-`, `_` and `.` left out) of addresses that send by themselves and read
/// no answer begin: sign-in codes, notifications, delivery reports.
const SENDS_ONLY: [&str; 6] = [
    "noreply",
    "donotreply",
    "notification",
    "mailerdaemon",
    "postmaster",
    "bounce",
];

/// Whether nobody would read an answer to mail conversation `c`: every address of its person only
/// sends ([`SENDS_ONLY`]), and the last mail names no other address to answer to, as a site's
/// contact form does.
async fn takes_no_answer(r: &mut dyn TenantRepos, c: &Conversation) -> Result<bool, AppError> {
    let mut emails = r
        .identities()
        .list(c.person_id)
        .await?
        .into_iter()
        .filter(|i| i.channel == IdentityChannel::Email)
        .peekable();
    if emails.peek().is_none() || !emails.all(|i| sends_only(&i.value_normalized)) {
        return Ok(false);
    }
    let last = r
        .messages()
        .recent(c.id, 20)
        .await?
        .into_iter()
        .rfind(|m| m.direction == Direction::Inbound);
    let Some(id) = last.and_then(|m| m.external_id) else {
        return Ok(true);
    };
    let events = r
        .inbound_events()
        .mail_events(c.capability_id, &[id])
        .await?;
    Ok(!events.iter().any(|e| {
        let answer_to = e.payload["raw"]["reply_to"].as_str().unwrap_or_default();
        super::copies::people(answer_to)
            .iter()
            .any(|(_, address)| !sends_only(address))
    }))
}

fn sends_only(address: &str) -> bool {
    let local: String = address
        .split('@')
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| !matches!(c, '-' | '_' | '.'))
        .collect::<String>()
        .to_ascii_lowercase();
    SENDS_ONLY.iter().any(|start| local.starts_with(start))
}

/// Read all pages before deriving queues, so hidden rows never consume a caller's limit.
pub(crate) async fn all_conversations(
    r: &mut dyn TenantRepos,
) -> Result<Vec<Conversation>, AppError> {
    let mut out = Vec::new();
    let mut after = None;
    loop {
        let rows = r
            .conversations()
            .page(
                &ConversationListing::queue(ConversationQueue::All),
                after,
                500,
            )
            .await?;
        let more = rows.len() == 500;
        after = rows.last().map(|c| (c.created_at, c.id));
        out.extend(rows);
        if !more {
            return Ok(out);
        }
    }
}

pub async fn pending(deps: &Deps, ctx: &Ctx) -> Result<PendingOut, AppError> {
    ctx.require(Permission::InboxWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    pending_in(deps, r.as_mut(), ctx).await
}
/// The caller's inbox work. An agent is not offered the conversations the automatic replies
/// answer (`autoreply::serving`), so the two never both answer; an agent's `inbox.reply` to one is
/// still allowed.
pub(crate) async fn pending_in(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
) -> Result<PendingOut, AppError> {
    let served = if matches!(ctx.actor, Actor::Agent { .. }) {
        super::autoreply::serving(deps, r).await?
    } else {
        Vec::new()
    };
    let conversations = all_conversations(r).await?;
    let mut out = PendingOut {
        ours: vec![],
        reopen_questions: vec![],
        merges: vec![],
        tasks_due: vec![],
        public_due: vec![],
        approvals: vec![],
        closed: Default::default(),
    };
    let people_with_conversations: std::collections::BTreeSet<_> =
        conversations.iter().map(|c| c.person_id).collect();
    let mut visible_people = std::collections::BTreeSet::new();
    for c in conversations {
        if !visible(ctx, c.executor) {
            continue;
        }
        let Some(person) = r.people().get(c.person_id).await? else {
            continue;
        };
        if person.erased_at.is_some() || person.merged_into.is_some() {
            continue;
        }
        visible_people.insert(c.person_id);
        if c.state != ConvState::Ours {
            continue;
        }
        if let Some(channel) = public_channel_for_kind(&c.kind_key) {
            for item in r.public_items().for_conversation(c.id).await? {
                if item.awaiting() {
                    out.public_due.push(PublicDue {
                        conversation_id: c.id,
                        item_id: item.id,
                        channel,
                        awaiting_since: item.created_at,
                        deadline: item.deadline,
                    });
                }
            }
        }
        if c.kind_key == "mailbox" && takes_no_answer(r, &c).await? {
            continue;
        }
        if super::active_or_latest_journey(r, c.person_id)
            .await?
            .is_some_and(|j| j.status == JourneyStatus::Lost)
        {
            out.reopen_questions.push(c);
        } else if !(served.contains(&c.capability_id.as_uuid()) && super::autoreply::answers(&c)) {
            // Kept from an agent while the replies answer it themselves (ours, the agent's):
            // the assistant talks first; a person takes over when they choose to.
            out.ours.push(c);
        }
    }
    // Imported/form contacts may have no conversation yet: their work is unassigned.
    let merges = r.merges().list_all().await?;
    for merge in merges.into_iter().filter(|m| m.status == "suggested") {
        let mut can_see = false;
        for person in [merge.source_id, merge.target_id] {
            if visible_people.contains(&person)
                || (!people_with_conversations.contains(&person)
                    && r.people()
                        .get(person)
                        .await?
                        .is_some_and(|p| p.erased_at.is_none() && p.merged_into.is_none()))
            {
                can_see = true;
            }
        }
        if can_see {
            out.merges.push(merge);
        }
    }
    // The tasks the automatic replies left the owner while the agent keeps the conversation
    // (`autoreply::keep`) are a person's to see, whoever holds the conversation.
    let asked = if matches!(ctx.actor, Actor::Human { .. }) {
        super::asked::asked(r).await?
    } else {
        super::asked::Asked::default()
    };
    for task in r.tasks().query(TaskQueue::All, None, ctx.now).await? {
        if asked.answered.contains(&task.id) {
            continue;
        }
        let Some(journey) = r.journeys().get(task.journey_id).await? else {
            continue;
        };
        let person_visible = asked.open.contains(&task.id)
            || visible_people.contains(&journey.person_id)
            || (!people_with_conversations.contains(&journey.person_id)
                && r.people()
                    .get(journey.person_id)
                    .await?
                    .is_some_and(|p| p.erased_at.is_none() && p.merged_into.is_none()));
        if task.due_at <= ctx.now
            && person_visible
            && visible(
                ctx,
                Executor::Human {
                    user_id: task.assignee,
                },
            )
        {
            out.tasks_due.push(task);
        }
    }
    out.public_due.sort_by_key(|d| {
        (
            d.deadline.is_none(),
            d.deadline,
            d.awaiting_since,
            d.item_id,
        )
    });
    if matches!(ctx.actor, Actor::Human { .. }) {
        for row in held_replies(r, ctx.now).await? {
            let item_id = super::public::intent_of(&row.intent)?.map(|p| p.item_id);
            let deadline = match item_id {
                Some(id) => r.public_items().get(id).await?.and_then(|i| i.deadline),
                None => None,
            };
            let blocked = super::reply_state::held_reason(deps, r, ctx, &row).await?;
            out.approvals.push(Approval {
                blocked,
                outbox_id: row.id,
                conversation_id: row.conversation_id,
                item_id,
                deadline,
            });
        }
    }
    let mut capabilities = super::reply_state::Capabilities::default();
    for c in &out.ours {
        let state = super::reply_state::at_a_glance(r, ctx, &mut capabilities, c).await?;
        if let Some(reason) = state.and_then(|state| state.reason) {
            out.closed.insert(c.id, reason);
        }
    }
    // The few held replies are judged by the whole fence, which also reads the person.
    for id in out.approvals.iter().map(|a| a.conversation_id) {
        let Some(c) = r.conversations().get(id).await? else {
            continue;
        };
        if let Some(reason) = super::reply_state::reason(deps, r, ctx, &c).await? {
            out.closed.insert(id, reason);
        }
    }
    Ok(out)
}

pub async fn context(deps: &Deps, ctx: &Ctx, id: ConversationId) -> Result<ContextOut, AppError> {
    ctx.require(Permission::InboxWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let conversation = r
        .conversations()
        .get(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such conversation"))?;
    let person = r
        .people()
        .get(conversation.person_id)
        .await?
        .ok_or_else(|| AppError::not_found("no such person"))?;
    let journey = super::active_or_latest_journey(r.as_mut(), person.id).await?;
    let (events, open_tasks) = if let Some(j) = &journey {
        (
            r.journeys().events(j.id, 10).await?,
            r.tasks()
                .list(j.id)
                .await?
                .into_iter()
                .filter(|t| t.status == TaskStatus::Open)
                .collect(),
        )
    } else {
        (vec![], vec![])
    };
    let mut recent = all_conversations(r.as_mut()).await?;
    recent.retain(|c| c.person_id == person.id);
    recent.sort_by_key(|c| std::cmp::Reverse((c.updated_at, c.id)));
    recent.truncate(10);
    let mut latest = Vec::new();
    for c in recent {
        let messages = r.messages().recent(c.id, 3).await?;
        latest.push((c, messages));
    }
    // Every listed message's files in two reads, whatever the number of conversations.
    let ids: Vec<MessageId> = latest
        .iter()
        .flat_map(|(_, messages)| messages.iter().map(|m| m.id))
        .collect();
    let files = r.mail_files().for_messages(&ids).await?;
    let media = r.message_media().for_messages(&ids).await?;
    let outbox = r.outbox().for_messages(&ids).await?;
    let mut mail = std::collections::HashMap::new();
    for (conversation, messages) in &latest {
        mail.extend(
            super::original::mail_fields(r.as_mut(), conversation, messages, &outbox).await?,
        );
    }
    let recent_conversations = latest
        .into_iter()
        .map(|(conversation, messages)| RecentConversation {
            conversation,
            messages: messages
                .into_iter()
                .map(|message| RecentMessage {
                    attachments: super::media::views(message.id, &files, &media),
                    mail: mail.remove(&message.id),
                    message,
                })
                .collect(),
        })
        .collect();
    let mut prohibitions = Vec::new();
    if journey
        .as_ref()
        .is_some_and(|j| j.status == JourneyStatus::Lost)
    {
        prohibitions.push("lost".into());
    }
    if matches!(ctx.actor, Actor::Agent { .. })
        && matches!(conversation.executor, Executor::Human { .. })
    {
        prohibitions.push("human_held_for_agent".into());
    }
    let live = crate::usecases::knowledge::read::Live::read_for(r.as_mut(), "inbox").await?;
    let frame = r.strategy().current_approved().await?;
    match (&live, &frame) {
        (Some(k), _) => prohibitions.extend(k.settings.prohibitions.iter().cloned()),
        (None, Some(v)) => prohibitions.extend(v.sections.prohibitions.iter().cloned()),
        (None, None) => {}
    }
    let strategy_guidance = if let Some(v) = &frame {
        let closing = live.as_ref().map(|k| k.closing()).unwrap_or_default();
        let hypotheses = r
            .hypotheses()
            .list(v.id)
            .await?
            .into_iter()
            .filter(|h| {
                h.state.is_live()
                    && (h.channel == conversation.kind_key || h.channel == "any")
                    && !content::owner_request::is(ctx.workspace_id, h.id)
                    && !closing.contains(&h.id)
            })
            .collect();
        Some(StrategyGuidance {
            summary: match &live {
                Some(k) => k.identity(Some(v)),
                None => v.sections.identity.clone(),
            },
            segments: v.sections.audience.clone(),
            hypotheses,
        })
    } else {
        None
    };
    let knowledge = live.as_ref().map(|k| k.brief());
    let labels = super::dictionaries::status_labels(r.as_mut()).await?;
    let prospect = crate::usecases::prospects::promote::summary_for(r.as_mut(), person.id).await?;
    let public = public_context(r.as_mut(), &conversation).await?;
    let reply = super::reply_state::of(deps, r.as_mut(), ctx, &conversation).await?;
    Ok(ContextOut {
        status_labels: labels.effective,
        status_label_overrides: labels.overrides,
        person,
        journey,
        events,
        open_tasks,
        recent_conversations,
        strategy_guidance,
        prohibitions,
        knowledge,
        prospect,
        reply,
        public,
    })
}

/// Runs in the membership-removal transaction under the inbox workspace lock.
pub(crate) async fn departure(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    user: UserId,
) -> Result<(), AppError> {
    r.people().lock_workspace().await?;
    r.people().set_write_time(ctx.now).await?;
    for c in all_conversations(r).await? {
        if c.executor
            == (Executor::Human {
                user_id: Some(user),
            })
        {
            let generation = r
                .conversations()
                .update_executor(c.id, Executor::Human { user_id: None })
                .await?;
            super::record(
                r,
                ctx,
                "inbox.executor_departed",
                "conversation",
                c.id,
                serde_json::json!({"generation":generation}),
            )
            .await?;
        }
    }
    for j in r.journeys().open_owned_by(user).await? {
        r.journeys().assign_owner(j.id, None).await?;
        crate::usecases::distribution::record_member_left(deps, ctx, r, j.id).await?;
        super::record(
            r,
            ctx,
            "inbox.owner_departed",
            "journey",
            j.id,
            serde_json::json!({}),
        )
        .await?;
    }
    Ok(())
}

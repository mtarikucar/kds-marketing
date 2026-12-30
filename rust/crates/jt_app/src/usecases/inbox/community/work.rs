//! The public side's work, as `work.pending` offers it ([`CommunityWork`]): to an agent what is
//! to be read, answered or prepared now, to a person what only a person ends or approves. Read,
//! never stored: an item goes away by itself once its look is taken or its record moves on.

use crate::usecases::inbox::reply_state::{Capabilities, at_a_glance};
use jt_inbox::{ConvState, ConversationId};
use jt_ledger::Actor;
use jt_tenancy::Permission;
use serde::Serialize;
use time::{Duration, OffsetDateTime, Weekday};
use uuid::Uuid;

use super::*;
use crate::usecases::inbox::context::all_conversations;
use crate::usecases::modules;

/// How often the comments are looked at on a working day, and at the weekend.
const ROUND: Duration = Duration::hours(4);
const WEEKEND_ROUND: Duration = Duration::hours(12);
/// How often an open crisis is looked at.
const CRISIS_ROUND: Duration = Duration::minutes(30);
const DAILY: Duration = Duration::hours(20);
/// A post is watched over this long after it is out, a look this often: what comes then decides
/// how far the platform carries it, and a question answered at once is the one that sells.
const FIRST_HOUR: Duration = Duration::hours(1);
const FIRST_HOUR_ROUND: Duration = Duration::minutes(15);
/// A post nobody has looked at since it went out still gets its look this long.
const FRESH: Duration = Duration::hours(12);
/// The days after which a silent customer is left alone.
const FOLLOW_UNTIL: Duration = Duration::days(7);
/// The most records of one kind offered one by one.
const MAX_OFFERED: usize = 10;

/// What is to be done.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CommunityTask {
    /// Comments nobody has read as praise, complaint, spam…
    Label,
    /// A complaint whose customer has no answer yet.
    CaseReply,
    /// An open crisis is looked at again.
    CrisisWatch,
    /// An ended crisis has no lessons written.
    CrisisReview,
    /// A post just went out: its first comments are answered while it is fresh.
    FirstHour,
    /// The accounts' comments are due a look.
    CommentsRound,
    /// The places the business is reviewed at are due a look.
    Reviews,
    /// A comment or review read outside waits for its answer.
    OutsideReply,
    /// Comments worth making under others' posts are proposed for today.
    Engage,
    /// A customer who fell silent after our last word is reminded once.
    FollowUp,
    /// The month's most regular customers are looked at.
    Loyal,
    /// Answers, crisis statements or the blocking rule are not written yet.
    Prepare,
    /// For a person: a complaint only they end.
    Case,
    /// For a person: a crisis is open.
    Crisis,
    /// For a person: jobs to finish on a phone.
    Hands,
    /// For a person: crisis statements that wait for their approval.
    Statements,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CommunityWork {
    pub task: CommunityTask,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<ConversationId>,
    pub count: u32,
    /// Why the conversation takes no message now (`inbox::reply_state`); absent when it does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closed: Option<String>,
}

impl CommunityWork {
    fn many(task: CommunityTask, count: usize) -> Self {
        Self {
            task,
            record_id: None,
            conversation_id: None,
            count: u32::try_from(count).unwrap_or(u32::MAX),
            closed: None,
        }
    }
    fn of(task: CommunityTask, row: &CommunityRecord) -> Self {
        Self {
            task,
            record_id: Some(row.id),
            conversation_id: row.conversation_id,
            count: 1,
            closed: None,
        }
    }
}

impl CommunityTask {
    /// Whether only a person finishes it.
    pub(crate) fn for_person(self) -> bool {
        use CommunityTask::*;
        match self {
            Case | Crisis | Hands | Statements => true,
            Label | CaseReply | CrisisWatch | CrisisReview | FirstHour | CommentsRound
            | Reviews | OutsideReply | Engage | FollowUp | Loyal | Prepare => false,
        }
    }

    pub(crate) fn priority(self) -> u8 {
        use CommunityTask::*;
        match self {
            CaseReply | CrisisWatch | Crisis | Case => 1,
            Label | FirstHour | CrisisReview | OutsideReply | FollowUp | Hands | Statements => 2,
            CommentsRound | Reviews | Engage | Loyal | Prepare => 3,
        }
    }

    /// The use case that clears it.
    pub(crate) fn cleared_by(self) -> &'static str {
        use CommunityTask::*;
        match self {
            Label => "inbox.public.label",
            CaseReply => "inbox.reply",
            CrisisWatch | FirstHour | CommentsRound | Reviews | Engage | Loyal | FollowUp => {
                "inbox.community.check"
            }
            Prepare | Statements => "inbox.community.set",
            CrisisReview | OutsideReply | Case | Crisis | Hands => "inbox.community.update",
        }
    }

    pub(crate) fn hint(self) -> &'static str {
        use CommunityTask::*;
        match self {
            Label => {
                "Read the unlabelled comments (jeeta_inbox_conversations_list, \
                 jeeta_inbox_context) and say what each is with jeeta_inbox_public_label: \
                 question, praise, complaint, sale, spam, abuse or other, with a one-word topic. \
                 A complaint opens a case; spam and abuse are hidden by the system. Then answer \
                 the ones that need it, in the business's voice and never with the same words twice."
            }
            CaseReply => {
                "A complaint waits for its first answer, due two hours after it came. Read \
                 jeeta_inbox_community_get (the case, the answers kept for complaints) and \
                 jeeta_inbox_context, then answer with jeeta_inbox_reply: under the comment one \
                 calm sentence that asks them to go on in private, the matter itself in a private \
                 message. Promise nothing the knowledge base does not say, and ask for no contact \
                 data in public. When closed is set the conversation takes no message: use a way \
                 that reply.ways of jeeta_inbox_context names. A person ends the case."
            }
            CrisisWatch => {
                "A crisis is open. Read jeeta_inbox_community_get, look at the new comments and \
                 messages, label them, and raise the level with jeeta_inbox_community_update when \
                 it grew. Answer only with the approved crisis statement; without one, answer \
                 nobody in public and ask a person. Then record the look with \
                 jeeta_inbox_community_check (what: crisis)."
            }
            CrisisReview => {
                "The crisis is over. Within 48 hours write what set it off, how fast it was \
                 answered, what worked and what changes, with jeeta_inbox_community_update \
                 (action: review)."
            }
            FirstHour => {
                "A post went out just now and its first hour counts most. Read its new comments \
                 (jeeta_inbox_conversations_list, jeeta_inbox_context), answer the questions at \
                 once and thank who wrote, each in its own words, and label them. Then record the \
                 look with jeeta_inbox_community_check (what: comments), also when nobody has \
                 written yet; the work comes back until the hour is over."
            }
            CommentsRound => {
                "The accounts' comments are due a look: read the newest conversations on posts, \
                 answer what is owed, label the rest. For an account Jeeta cannot read, use your \
                 own tools and record what you find with jeeta_inbox_community_open (kind: \
                 outside). Then record the look with jeeta_inbox_community_check (what: comments)."
            }
            Reviews => {
                "Open each address in review_places (jeeta_inbox_community_get) with your own \
                 web tools. Record every new review with jeeta_inbox_community_open (kind: \
                 outside, with its url, rating and author) and the answer you propose in reply. \
                 Then record the look with jeeta_inbox_community_check (what: reviews)."
            }
            OutsideReply => {
                "A comment or review read outside Jeeta has no answer. Post it with your own \
                 tools when you can and mark it with jeeta_inbox_community_update (action: \
                 replied, text). When you cannot, open a hand job (jeeta_inbox_community_open, \
                 kind: hand, job: reply) with the words to post, and close this record with that \
                 as its outcome."
            }
            Engage => {
                "Propose today's comments under others' posts: people in the business's town or \
                 trade and its regular customers, never rivals' customers and never an \
                 advertisement. For each open a hand job (jeeta_inbox_community_open, kind: hand, \
                 job: engage) with the post's url and the exact words in reply; count is how \
                 many. A person posts them. Then record the look with \
                 jeeta_inbox_community_check (what: engage)."
            }
            FollowUp => {
                "The customer has not answered our last message. Read jeeta_inbox_context; when a \
                 reminder makes sense, send one short, friendly question with jeeta_inbox_reply. \
                 When closed is set the channel takes no message: use a way that \
                 reply.ways of jeeta_inbox_context names, or open a hand job (kind: hand, job: \
                 other). Either way record it with jeeta_inbox_community_check (what: \
                 follow_up, conversation_id): each silence is reminded of once."
            }
            Loyal => {
                "Read jeeta_inbox_community_report: its regulars wrote and commented on most days. \
                 Choose who deserves a thank-you, a gift or an invitation to be shown, write it \
                 as a note on the person or a hand job, and record the look with \
                 jeeta_inbox_community_check (what: loyal)."
            }
            Prepare => {
                "What the business says in each situation is not written yet: read gaps in \
                 jeeta_inbox_community_get and the knowledge base, then write with \
                 jeeta_inbox_community_set at least ten answers (praise, complaint and abuse \
                 among them), a statement for each crisis situation, and the rule for blocking \
                 someone. Keep every answer already there. A person approves the crisis statements."
            }
            Case => {
                "Read the complaint and what was answered; once it is settled, end it and say how."
            }
            Crisis => {
                "Decide what is said and when the posts start again; end the crisis once it is over."
            }
            Hands => "Finish these on your phone: no platform lets Jeeta do them.",
            Statements => {
                "Read the crisis statements and approve the ones that may be used as they are."
            }
        }
    }
}

/// How long ago `what` was last looked at, against `every`.
fn due(
    checks: &std::collections::BTreeMap<String, OffsetDateTime>,
    what: &str,
    every: Duration,
    now: OffsetDateTime,
) -> bool {
    checks.get(what).is_none_or(|at| now - *at >= every)
}

/// The caller's community work; nothing where the inbox is not installed.
/// `comments_on` says that an account's comments arrive.
pub(crate) async fn pending_in(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    comments_on: bool,
) -> Result<Vec<CommunityWork>, AppError> {
    if !modules::installed(r, "inbox").await? {
        return Ok(Vec::new());
    }
    let s = r.workspace_policy().read().await?.inbox.community;
    let now = ctx.now;
    let open = |rows: Vec<CommunityRecord>| -> Vec<CommunityRecord> {
        let mut rows: Vec<_> = rows.into_iter().filter(|c| c.closed_at.is_none()).collect();
        rows.sort_by_key(|c| (c.due_at.is_none(), c.due_at, c.opened_at));
        rows
    };
    let cases = open(
        r.community()
            .list(RecordKind::Case, now, MAX_RECORDS)
            .await?,
    );
    let hands_read = r
        .community()
        .list(RecordKind::Hand, now - Duration::days(14), MAX_RECORDS)
        .await?;
    let crises = r
        .community()
        .list(RecordKind::Crisis, now - Duration::days(14), MAX_RECORDS)
        .await?;
    let crisis = crises.iter().find(|c| c.closed_at.is_none());
    let manages = ctx.permissions.contains(&Permission::InboxManage);
    let mut out = Vec::new();

    if matches!(ctx.actor, Actor::Human { .. }) {
        out.extend(crisis.map(|c| CommunityWork::of(CommunityTask::Crisis, c)));
        out.extend(
            cases
                .iter()
                .take(MAX_OFFERED)
                .map(|c| CommunityWork::of(CommunityTask::Case, c)),
        );
        let hands = open(hands_read).len();
        if hands > 0 {
            out.push(CommunityWork::many(CommunityTask::Hands, hands));
        }
        let waiting = s
            .replies
            .iter()
            .filter(|a| CRISIS_SITUATIONS.contains(&a.situation.as_str()) && !a.approved)
            .count();
        if manages && waiting > 0 {
            out.push(CommunityWork::many(CommunityTask::Statements, waiting));
        }
        return Ok(out);
    }

    let checks = last_checks(r, now).await?;
    let every = |what: &str, every: Duration| due(&checks, what, every, now);
    if let Some(c) = crisis
        && every("crisis", CRISIS_ROUND)
    {
        out.push(CommunityWork::of(CommunityTask::CrisisWatch, c));
    }
    out.extend(
        cases
            .iter()
            .filter(|c| c.data.replied_at.is_none() && c.conversation_id.is_some())
            .take(MAX_OFFERED)
            .map(|c| CommunityWork::of(CommunityTask::CaseReply, c)),
    );
    let new = unlabelled(r, now).await?.len();
    if new > 0 {
        out.push(CommunityWork::many(CommunityTask::Label, new));
    }
    out.extend(
        crises
            .iter()
            .filter(|c| c.closed_at.is_some() && c.data.review.is_none())
            .take(1)
            .map(|c| CommunityWork::of(CommunityTask::CrisisReview, c)),
    );
    let outside = open(
        r.community()
            .list(RecordKind::Outside, now, MAX_RECORDS)
            .await?,
    );
    out.extend(
        outside
            .iter()
            .take(MAX_OFFERED)
            .map(|c| CommunityWork::of(CommunityTask::OutsideReply, c)),
    );
    let round = match now.weekday() {
        Weekday::Saturday | Weekday::Sunday => WEEKEND_ROUND,
        _ => ROUND,
    };
    if comments_on && fresh_post(r, checks.get("comments").copied(), now).await? {
        out.push(CommunityWork::many(CommunityTask::FirstHour, 1));
    } else if comments_on && every("comments", round) {
        out.push(CommunityWork::many(CommunityTask::CommentsRound, 1));
    }
    if !s.review_places.is_empty() && every("reviews", DAILY) {
        out.push(CommunityWork::many(
            CommunityTask::Reviews,
            s.review_places.len(),
        ));
    }
    if manages && gaps(&s).iter().any(|g| AGENT_GAPS.contains(g)) {
        out.push(CommunityWork::many(CommunityTask::Prepare, 1));
    }
    // In a crisis nobody is written to who did not write first.
    if crisis.is_some() {
        return Ok(out);
    }
    if comments_on && s.engage_per_day > 0 && every("engage", DAILY) {
        let mut engage: Vec<&CommunityRecord> = hands_read
            .iter()
            .filter(|c| c.data.job.as_deref() == Some("engage"))
            .collect();
        engage.sort_by_key(|c| std::cmp::Reverse(c.opened_at));
        // Nobody posts them: proposing more would only fill the list.
        let ignored = engage.len() >= 5
            && engage[..5]
                .iter()
                .all(|c| c.data.outcome.as_deref() == Some("expired"));
        if !ignored && engage.iter().all(|c| c.closed_at.is_some()) {
            out.push(CommunityWork::many(
                CommunityTask::Engage,
                usize::from(s.engage_per_day),
            ));
        }
    }
    if s.follow_up_days > 0 {
        out.extend(silent(r, now, s.follow_up_days).await?);
    }
    if comments_on
        && now.day() <= 7
        && r.community()
            .by_key(RecordKind::Check, &loyal_key(now))
            .await?
            .is_none()
    {
        out.push(CommunityWork::many(CommunityTask::Loyal, 1));
    }
    // A message to write in a conversation that takes none now says so beforehand.
    let mut capabilities = Capabilities::default();
    for w in &mut out {
        let (CommunityTask::CaseReply | CommunityTask::FollowUp, Some(id)) =
            (w.task, w.conversation_id)
        else {
            continue;
        };
        if let Some(c) = r.conversations().get(id).await? {
            w.closed = at_a_glance(r, ctx, &mut capabilities, &c)
                .await?
                .and_then(|state| state.reason);
        }
    }
    Ok(out)
}

/// Whether a post that just went out waits for a look at its comments, last looked at `looked`.
async fn fresh_post(
    r: &mut dyn TenantRepos,
    looked: Option<OffsetDateTime>,
    now: OffsetDateTime,
) -> Result<bool, AppError> {
    for p in r
        .studio()
        .publications_between(now - FRESH, now + Duration::SECOND)
        .await?
    {
        let since = now - p.published_at;
        let unseen = looked.is_none_or(|at| at < p.published_at);
        let again = since < FIRST_HOUR && looked.is_none_or(|at| now - at >= FIRST_HOUR_ROUND);
        if since.is_negative() || since >= FRESH || !(unseen || again) {
            continue;
        }
        // A story takes no comments.
        let story = r
            .studio_posts()
            .get_post(p.slot_id)
            .await?
            .is_some_and(|post| post.format == jt_studio::PostFormat::Story);
        if !story {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The customers who wrote, were answered soon after, and have not written since `days` days:
/// each silence once.
async fn silent(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
    days: u8,
) -> Result<Vec<CommunityWork>, AppError> {
    let mut out = Vec::new();
    for c in all_conversations(r).await? {
        let (Some(theirs), Some(ours)) = (c.last_inbound_at, c.last_outbound_at) else {
            continue;
        };
        if c.state != ConvState::Theirs
            || jt_inbox::public_channel_for_kind(&c.kind_key).is_some()
            || ours <= theirs
            || ours - theirs > Duration::days(2)
            || now - ours < Duration::days(i64::from(days))
            || now - ours > FOLLOW_UNTIL
        {
            continue;
        }
        if r.journeys().open_for(c.person_id).await?.is_some()
            && r.community()
                .by_key(RecordKind::Check, &follow_key(c.id, ours))
                .await?
                .is_none()
        {
            out.push(CommunityWork {
                task: CommunityTask::FollowUp,
                record_id: None,
                conversation_id: Some(c.id),
                count: 1,
                closed: None,
            });
            if out.len() == MAX_OFFERED {
                break;
            }
        }
    }
    Ok(out)
}

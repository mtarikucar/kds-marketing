//! What is pending for the workspace, and the agent's check-in (spec B11): `work.pending`,
//! `work.checkin` and `work.set_checkin_interval`.
//!
//! **Pending work** is the agent's entry point: the knowledge base's state, the items to act on
//! (most urgent first) and whether the agent is overdue. It is exempt from the strategy gate, and
//! from the workspace-status check while the workspace awaits payment (not while it is
//! suspended), since an agent asks it before the knowledge base has a card. `strategy` is kept,
//! reduced, for older routines (design 2026-11-19 D23): `missing` without a frame, `{approved:
//! {number}}` with one. The items:
//!
//! - `KnowledgeEmpty` (priority 1): no live card has text (design 2026-11-19 §4.5.1), for a person
//!   holding `team.manage`: the modules work, on fallbacks, until the owner writes one;
//! - `KnowledgeDerive` (2): a card the posting part of the frame is derived from changed after
//!   its last derivation, for an agent holding `content.work`; the prospecting part's, for one
//!   holding `prospects.work` (§4.10.4). Listed at once, with no quiet delay (§4.10.9);
//! - `KnowledgeNote` (2): each open note of the owner's no other agent holds a live claim on, for
//!   an agent with any work permission (§4.8);
//! - `KnowledgeProposal` (3): each pending proposal, for a person holding `team.manage`;
//! - `ReconnectConnector` (1): each capability reached through a connector that reads
//!   `unreachable` because its provider no longer accepts its login (a probe failed with `Auth`:
//!   `connector_public.reconnect_required`);
//! - `VerifyCapability` (2): each capability reached through an agent or a device that reads
//!   `declared` or `stale` (a lapsed verification is asked for again), but one of a kind verified
//!   by its heartbeat (a voice bridge, a phone);
//! - `VoiceBridgeOffline` (2): each voice bridge that reads `declared`, `stale` or `unreachable`:
//!   only its own registration verifies it, so no evidence is asked for;
//! - `PhoneOffline` (2): each phone that reads `declared`, `stale` or `unreachable`: only its
//!   device bridge's registration verifies it, so no evidence is asked for either. Each kind
//!   verified by its heartbeat has its own item ([`offline_item`]), so a phone is never reported
//!   as a voice bridge;
//! - `ConnectConnector` (2): each capability reached through a connector that reads `declared`
//!   (M1b sets connectors up);
//! - `InboundEvents` (2): inbound events (webhooks, polls) not yet acknowledged, with how many
//!   (counted up to [`INBOUND_EVENTS_COUNT_CAP`]: a count of the cap means at least that many),
//!   only for a caller who may acknowledge them ([`events::ACK_PERMISSION`]): anyone else would
//!   see an item they could never clear;
//! - `StudioShootRequest` (3, for an agent the last of them: it cannot film): each open request
//!   of the çekim listesi, for a caller with `materials.work`, with or without an approved strategy (the materials library needs none);
//! - `IdeasPlanAhead` (3): the weeks ahead with too few planned posts, and the ideas whose shoot
//!   did not come in time (`social::outlook`), one item for each empty day, for an agent that may
//!   write ideas;
//! - `IdeasBoard` (3): what the ideas are planned from and is missing (`usecases::board`), one item
//!   for each piece and a few at a time, and `IdeasHookScore` (3): a planned idea whose hook another agent wrote and nobody
//!   scored, for an agent that may write ideas;
//! - `IdeasOffer` (2): a campaign an agent planned that promises a discount or costs money, for a
//!   person who manages content;
//! - `ShowcaseQuotes` (2): prices other businesses asked for a module this one offers, agreed to and
//!   waiting to be opened, or named to this one, for who may answer them (`capabilities.manage`), and `ShowcaseReviews`
//!   (2): module versions waiting for the showcase's reviewer, for that person (`usecases::showcase`);
//! - `ReviewDue` (2 or 3): a review whose day came (`results::reviews`), at most two at a time, for an
//!   agent holding `flow.work` and what the review reads;
//! - `StudioPostRequest` (2): each open package request (olay-driven publishing), for a
//!   caller with `social.work` while a frame exists;
//! - `StudioSlot` (1 when overdue, else 2): each Studio slot to prepare or send; a planned post
//!   only from its preparation start;
//! - `DeclareFirstCapability` (3): no capability that is not retired; with the items to verify
//!   and to connect a capability, only for a caller holding `capabilities.manage`;
//! - `ResearchDue` (3): each open research task that may still record prospects today, and
//!   `ProspectsToScore` (3): `new` prospects without a score under the current rubric, and
//!   `ProspectsToPromote` (3): qualified prospects not promoted yet, only for a
//!   caller holding `prospects.work` while the frame has prospecting on (spec
//!   2026-10-30-leads-pool-outreach-design.md §3.17);
//! - `UnprocessedMessages` (1): customer messages the inbox could not process (failing for more
//!   than `UNPROCESSED_FAILING_AFTER`, or given up less than `UNPROCESSED_ABANDONED_FOR` ago),
//!   for a person holding `inbox.manage`, never an agent: it clears itself as they are processed
//!   or age out, and an agent reads them with `events.list` (`unprocessed`);
//! - `OwnerlessJourneys` (2): every open journey without an owner, whatever the cause (nobody
//!   eligible, the manual mode, a v1 import, a manager's unassignment), with the longest-open
//!   one, and `AssignmentStalled` (2): assignments past their SLA after the last reassignment,
//!   only for a caller holding `inbox.manage` (spec §3.9: no journey is silently ownerless);
//! - `PersonalizationDue` (2): a campaign's enrollments due within a day whose next step misses
//!   a `custom.*` value, `CampaignBlocked` (2): a campaign paused for its bounces, complaints,
//!   mailbox or the knowledge gate, or waiting for an İYS connection, `CampaignApproval` (2): a campaign waiting for approval (a person with
//!   `outreach.manage` only), and `PromotedNotContacted` (3): promoted prospects nobody wrote to
//!   in two days, for a caller holding `outreach.work` (leads spec §3.17, D69;
//!   `usecases::outreach::work`).
//!
//! Only the items the workspace's status lets be acted on are listed: each item is cleared by a
//! use case ([`WorkKind::cleared_by`]), and an item whose use case the workspace-status check
//! would refuse (`WORKSPACE_INACTIVE`) is left out. So while the workspace awaits payment only
//! the knowledge base's items are listed (`strategy.*` runs then; capabilities, connections and events
//! wait for the payment, though webhooks keep storing events meanwhile, which are listed once it
//! is active).
//!
//! Each item carries a hint in English, for the agent; the panel shows its own copy. No item
//! asks an agent to redo what a person already approved: a post a person approved stays as it
//! is unless a person asked for a change, and the hints say so.
//!
//! **Check-in.** The agent calls `jeeta_work_checkin` on its own schedule, at least once per
//! check-in interval (learned from its own check-ins, else
//! `WorkspacePolicy::agent_checkin_interval_minutes`, a day unless set: [`wake::interval_of`]),
//! and the system warns when it is late ([`agents::overdue`]). Besides, a person's action that
//! gives an agent work wakes it at its wake address, when it has one ([`wake`]); a check-in
//! drops the agent's pending wake when nothing was asked since it began. Every call an agent makes already moves its
//! connection's `last_seen_at` (the MCP gate counts it); the check-in itself is ledgered at most
//! once an hour per connection, so a tight loop does not flood the ledger. A check-in answers with
//! the caller seen at its own time, so an agent that was late is not told it is overdue by the
//! very call that ends its lateness.

use crate::usecases::{materials, social};
use jt_capability::{Capability, CapabilityId, EffectiveStatus, Reach};
use jt_knowledge::frame::DerivePart;
use jt_ledger::Actor;
use jt_strategy::StrategyVersionId;
use jt_tenancy::{AgentConnectionId, Permission};
use serde::Serialize;
use serde_json::json;
use time::{Duration, OffsetDateTime};

use super::calls::bridge::VOICE_BRIDGE_KIND;
use super::capabilities::CapabilityOut;
use super::devices::PHONE_KIND;
use super::{Deps, agents, connector, events, invalid, ledger_entry, wake};
use crate::catalog::status_exemption;
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::ports::flow::WaitingCount;
use crate::ports::{
    CHECKIN_ACTION, CapabilityFilter, MAX_AGENT_CHECKIN_INTERVAL_MINUTES,
    MIN_AGENT_CHECKIN_INTERVAL_MINUTES, TenantRepos, WorkspacePolicy,
};

/// How long after a connection's ledgered check-in the next one is answered without a ledger
/// entry.
pub const CHECKIN_LEDGER_RESOLUTION: Duration = Duration::hours(1);

/// The most unprocessed inbound events `InboundEvents` counts; past it the count reads as the cap
/// ("at least this many"), so asking what is pending never counts a whole backlog.
pub const INBOUND_EVENTS_COUNT_CAP: u32 = 1_000;

/// How soon an owed item's deadline makes it an `AnswerDeadline` item.
pub const ANSWER_DEADLINE_WINDOW: Duration = Duration::hours(24);

const CHECKIN: &str = CHECKIN_ACTION;

// ---------------------------------------------------------------------------------------------
// Outputs
// ---------------------------------------------------------------------------------------------

/// What is pending for the workspace, as the caller sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PendingOut {
    /// Where the knowledge base stands (design 2026-11-19 §5.2).
    pub knowledge: KnowledgeState,
    /// Deprecated, removed with the consultation tools: `"missing"` without a frame,
    /// `{"approved": {"number": n}}` with one.
    pub strategy: StrategyState,
    /// Most urgent first (priority 1 first), in a stable order within a priority.
    pub items: Vec<WorkItem>,
    /// What an agent owes the list ([`RULE`]); absent for a person.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule: Option<&'static str>,
    pub agent: AgentState,
}

/// Said beside the items to an agent: its saved instructions may be older than the kinds of work
/// Jeeta has today, and an agent that keeps to them would leave the new ones lying.
pub const RULE: &str = "These items are your whole job, whatever steps your own instructions list: \
    do every item your permissions allow, most urgent first, by its hint, also one of a kind your \
    instructions do not name. What your instructions forbid stays forbidden, and writing to a \
    customer or spending money is yours only when your instructions give it to you. Leave that, \
    and what the hint gives to a person. Then read this list again, until nothing you can do is \
    left.";

/// Where the knowledge base stands, as agents read it first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KnowledgeState {
    /// No live card has text (design §4.5.1): every module works on
    /// fallbacks and no automatic reply is sent.
    pub empty: bool,
    /// The knowledge base's revision (what `jeeta_strategy_frame_apply` names as `kb_revision`).
    pub revision: u64,
    /// The number of the frame in force; none before the first card text.
    pub frame: Option<i32>,
    /// The derivations a card change waits for.
    pub derive_due: Vec<DerivePart>,
}

/// The frame's state in the shape older routines read the strategy's (deprecated): no draft is
/// ever pending (the knowledge base has none).
///
/// On the wire `"missing"`, or `{"approved": {"number": 2}}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StrategyState {
    /// No frame yet: the knowledge base has no card text.
    Missing,
    /// Frame `number` is in force.
    Approved { number: i32 },
}

/// One thing to do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WorkItem {
    /// What to do; on the wire its name is `kind`, beside its fields.
    #[serde(flatten)]
    pub kind: WorkKind,
    /// 1 is the most urgent.
    pub priority: u8,
    /// What to do about it, in English, for the agent.
    pub hint: String,
}

/// The kinds of pending work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WorkKind {
    StudioSlot {
        slot_id: jt_studio::SlotId,
        overdue: bool,
    },
    StudioApproval {
        target: crate::ports::studio::ApprovalTarget,
    },
    StudioBudgetMove {
        budget_move_id: jt_studio::BudgetMoveId,
    },
    /// An open request of the çekim listesi: a material Studio needs and has not got (spec
    /// 2026-11-03 §4.6). Listed with or without an approved strategy, as the library is.
    StudioShootRequest {
        shoot_request_id: jt_studio::ShootRequestId,
    },
    /// An external agent may claim a pending material analysis, or reclaim its expired lease.
    /// Listed without an approved strategy; live leases and terminal results are not work.
    StudioMaterialAnalysis {
        material_id: jt_studio::MaterialId,
        expected_revision: u64,
        /// A person dropped it with no olay (design 2026-11-18 §3): file it with the analysis.
        unfiled: bool,
    },
    /// A human-requested derivative for an external agent to produce with its own tools.
    /// A production project needs missing materials or canonical output planning.
    ContentArea {
        project_id: uuid::Uuid,
        expected_revision: u64,
        redo_note: Option<String>,
        /// What the studio expects next of the area (design 2026-11-29 §10.5); absent when it
        /// could not be read (`jeeta_content_studio_get` says it).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        studio: Option<Box<super::content::studio::StudioSummary>>,
    },
    /// An agent key that holds `content.work` and never declared its generation models (design
    /// 2026-11-29 §9.2, §10.5).
    StudioModelsDeclare,
    /// A step the agent did in guided mode waits for the person's approval (design 2026-11-29
    /// §10.5).
    ContentStepApproval {
        project_id: uuid::Uuid,
        node: String,
    },
    /// The agent's re-plan could not place some of the person's changes (§4.4).
    ContentEditConflict {
        project_id: uuid::Uuid,
        edit_id: jt_studio::EditId,
    },
    ContentMaterialRequest {
        project_id: uuid::Uuid,
        request_id: uuid::Uuid,
    },
    ContentAreaHeld {
        project_id: uuid::Uuid,
    },
    /// The calendar has empty weeks ahead, or a planned idea's shoot did not come in time
    /// (`social::outlook`): an agent plans what is missing.
    IdeasPlanAhead(social::outlook::PlanJob),
    /// What the ideas are planned from and is missing (`usecases::board`), one piece of it: a
    /// trend to decide on, a campaign without ideas, one more competitor or series, the writing
    /// rules, a profile nobody looked at.
    IdeasBoard(super::board::BoardJob),
    /// A planned idea whose hook nobody scored: another agent than its writer does.
    IdeasHookScore {
        idea_id: jt_studio::IdeaId,
    },
    /// An agent planned a campaign that promises something or costs money: a person agrees to it
    /// or not.
    IdeasOffer {
        record_id: uuid::Uuid,
    },
    /// Other businesses asked the price of a module this one offers, or said yes to it and wait
    /// for the module to be opened (`usecases::showcase`).
    ShowcaseQuotes {
        count: u32,
    },
    /// Module versions waiting for the showcase's reviewer.
    ShowcaseReviews {
        count: u32,
    },
    /// A review is due (`results::reviews`): a report on its day, or one of the checks an agency
    /// repeats. At most `MAX_REVIEWS_DUE` at a time. A report is urgent (2), and so is one check
    /// when none was written in the last `REVIEW_REST`; the others are 3.
    ReviewDue(super::results::reviews::DueOut),
    /// A platform version of a finished content package has no time yet (design 2026-11-10
    /// §7.2): the social module's agent gives it one.
    SocialSchedule {
        project_id: uuid::Uuid,
        version_id: uuid::Uuid,
    },
    /// A scheduled post its maker has left: an agent looks at it once more before it goes out
    /// (`social::final_check`).
    SocialFinalCheck(super::social::final_check::DueCheck),
    /// An ad campaign waits for its plan, or the provider turned one of its ads down (design
    /// 2026-11-10 §8): the ads module's agent claims it.
    AdsCampaignPlan {
        campaign_id: uuid::Uuid,
        expected_revision: u64,
        /// What the provider said of the ad it turned down, for a rejected campaign.
        rejected: Option<String>,
    },
    /// A running ad campaign nobody looked at today: the agent reads it and makes a move.
    AdsCampaignReview {
        campaign_id: uuid::Uuid,
    },
    /// A post did much better than the account's others and no campaign promotes it: the agent
    /// proposes one, which spends nothing until a person approves it.
    AdsBoost(super::ads::report::GoodPost),
    /// An agent proposed an ad campaign: a person approves or declines it.
    AdsCampaignProposal {
        campaign_id: uuid::Uuid,
    },
    /// An ad campaign waits for a person: its plan was refused three times, or the provider
    /// refused its build.
    AdsCampaignHeld {
        campaign_id: uuid::Uuid,
    },
    StudioMaterialProduction {
        production_id: uuid::Uuid,
        expected_revision: u64,
    },
    /// An open package request (spec 2026-11-03 D23): plan posts from its materials. Listed
    /// with an approved strategy only, as `studio.posts_propose` needs one.
    StudioPostRequest {
        post_request_id: jt_studio::PackageRequestId,
    },
    /// A visible conversation needs a reply.
    ReplyDue {
        conversation_id: jt_inbox::ConversationId,
        /// Whether it is a comment thread on a post rather than a message.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        comment: bool,
        /// Why the conversation takes no answer now (`inbox::reply_state`); absent when it does.
        #[serde(skip_serializing_if = "Option::is_none")]
        closed: Option<String>,
    },
    /// A lost journey needs a human reopening decision.
    ReopenQuestion {
        conversation_id: jt_inbox::ConversationId,
    },
    /// A visible contact has a merge suggestion.
    MergeSuggested {
        merge_id: jt_inbox::MergeId,
    },
    /// An owed comment of a visible conversation is due within
    /// [`ANSWER_DEADLINE_WINDOW`] (spec §3.11): the soonest first.
    AnswerDeadline {
        conversation_id: jt_inbox::ConversationId,
        item_id: Option<jt_inbox::PublicItemId>,
        #[serde(with = "time::serde::rfc3339")]
        deadline: OffsetDateTime,
    },
    /// A held reply waits for a human's approval (human callers only).
    ApproveReply {
        outbox_id: uuid::Uuid,
        conversation_id: jt_inbox::ConversationId,
        #[serde(with = "time::serde::rfc3339::option")]
        deadline: Option<OffsetDateTime>,
        /// Why approving it would be refused now, as for [`WorkKind::ReplyDue`].
        #[serde(skip_serializing_if = "Option::is_none")]
        closed: Option<String>,
    },
    /// The platform takes comments, but this Meta capability's grant lacks the comment
    /// permissions: reconnect it.
    EnableComments {
        capability_id: CapabilityId,
        name: String,
    },
    /// An open task has reached its due time.
    TaskDue {
        task_id: jt_inbox::TaskId,
    },
    /// The knowledge base is empty: the owner writes a card (a person with `team.manage`).
    KnowledgeEmpty,
    /// A card a part of the frame is derived from changed at `kb_revision`: derive `part` again
    /// and apply it with `jeeta_strategy_frame_apply`.
    KnowledgeDerive {
        kb_revision: u64,
        part: DerivePart,
    },
    /// The owner told the agents something: claim the note and file it.
    KnowledgeNote {
        note_id: jt_knowledge::KnowledgeNoteId,
        expected_revision: u64,
    },
    /// An agent proposed a change to the knowledge base: the owner adds or skips it.
    KnowledgeProposal {
        proposal_id: jt_knowledge::KnowledgeProposalId,
    },
    /// Verify an agent or device capability, for the first time or again (`stale`).
    VerifyCapability {
        capability_id: CapabilityId,
        name: String,
        stale: bool,
    },
    /// Declare something the workspace can act through.
    DeclareFirstCapability,
    /// Connect a declared connector capability (M1b sets connectors up).
    ConnectConnector {
        capability_id: CapabilityId,
        name: String,
    },
    /// Reconnect a connector capability whose credentials its provider no longer accepts.
    ReconnectConnector {
        capability_id: CapabilityId,
        name: String,
    },
    /// Read and acknowledge the inbound events not yet processed: `count` of them, counted up to
    /// [`INBOUND_EVENTS_COUNT_CAP`].
    InboundEvents {
        count: u32,
    },
    /// A voice bridge has not registered within its heartbeat, or never has: agent calls through
    /// it are refused until it does. `last_seen_at` is its last heartbeat.
    VoiceBridgeOffline {
        capability_id: CapabilityId,
        name: String,
        #[serde(with = "time::serde::rfc3339::option")]
        last_seen_at: Option<OffsetDateTime>,
    },
    /// A phone its device bridge has not listed within its heartbeat, or never has: commands for
    /// it are refused (`device_offline`) until a bridge lists it again. `last_seen_at` is the last
    /// registration that listed it.
    PhoneOffline {
        capability_id: CapabilityId,
        name: String,
        #[serde(with = "time::serde::rfc3339::option")]
        last_seen_at: Option<OffsetDateTime>,
    },
    /// An open research task may still record `remaining_today` prospects today.
    ResearchDue {
        task_id: jt_prospects::ResearchTaskId,
        remaining_today: u32,
    },
    /// `count` new prospects have no score under the approved rubric.
    ProspectsToScore {
        count: u32,
    },
    /// `count` qualified prospects wait for promotion into the inbox.
    ProspectsToPromote {
        count: u32,
    },
    /// `count` customer messages could not be processed: failing for a while, or given up on in
    /// the last two days. For people only.
    UnprocessedMessages {
        count: u32,
    },
    /// `count` open journeys have no owner; `oldest_journey_id` has waited longest.
    OwnerlessJourneys {
        count: u32,
        oldest_journey_id: Option<jt_inbox::JourneyId>,
    },
    /// `count` assignments passed their SLA after the last reassignment.
    AssignmentStalled {
        count: u32,
    },
    /// `count` active enrollments of a campaign are due within a day and miss a `custom.*` value
    /// their next step needs.
    PersonalizationDue {
        campaign_id: jt_outreach::CampaignId,
        count: u32,
    },
    /// A campaign was paused for `reason` (its bounces, its complaints, its mailbox, the
    /// strategy), not by hand, or its enrollments wait for an İYS connection
    /// (`iys_lookup_unavailable`).
    CampaignBlocked {
        campaign_id: jt_outreach::CampaignId,
        reason: &'static str,
    },
    /// A campaign's `revision` waits for a person's approval.
    CampaignApproval {
        campaign_id: jt_outreach::CampaignId,
        revision: u32,
    },
    /// `count` prospects promoted two to thirty days ago were not written to since.
    PromotedNotContacted {
        count: u32,
    },
    /// `count` records other modules put down, of the `kinds` module `module_id` consumes, wait
    /// for it in the module graph (`usecases::flow`): read them with `jeeta_flow_records`
    /// (`view: inbox`), work them, and mark each with `jeeta_flow_ack`.
    FlowInbox {
        module_id: String,
        count: u64,
        kinds: Vec<String>,
    },
    /// `count` calls of `services` wait for `module_id` (a module, or the agent itself) or are to
    /// be stopped (`usecases::services`): read them with `jeeta_flow_jobs` (`view: for_me`) and
    /// answer each with `jeeta_flow_service_answer`.
    ServiceCalls {
        module_id: String,
        count: u64,
        services: Vec<String>,
    },
    /// The public side's work (`usecases::inbox::community`): comments to label, complaints,
    /// a crisis, looks that are due, and what only a person finishes.
    Community(super::inbox::community::CommunityWork),
    /// A done order whose customer is to be asked for a video and a word, or (`answered`) has
    /// written since (`super::aftercare`).
    SalesThanks {
        order_id: uuid::Uuid,
        conversation_id: jt_inbox::ConversationId,
        answered: bool,
    },
    /// An open order an agent looks at: what held it was settled, or nobody touched it for days
    /// (`super::order_work`).
    SalesOrder(super::order_work::DueOrder),
    /// `count` people wait on the call `queues` the agent may take from, and a voice bridge can
    /// carry its calls (`super::calls::queue::due_for`).
    CallsDue {
        count: u32,
        queues: Vec<String>,
    },
}

/// Where an item of pending work sits in the module graph (`usecases::flow::graph`): the module
/// that does it and, when it is something flowing in, the consumer and the record kind it waits
/// as, with how many records it stands for.
pub(crate) struct GraphPlace {
    pub module: &'static str,
    pub input: Option<(&'static str, &'static str)>,
    pub count: u64,
}

/// The item's place in the graph; `None` for the workspace's own work (capabilities,
/// connections, devices, inbound events) and for a module's records, which the graph counts
/// from the records themselves.
pub(crate) fn graph_place(kind: &WorkKind) -> Option<GraphPlace> {
    use super::flow::kind::{CONTENT_PACKAGE, ENGAGEMENT, LEAD, MATERIAL, OLAY};
    let one = |module, input| {
        Some(GraphPlace {
            module,
            input,
            count: 1,
        })
    };
    let many = |module, input, count: u32| {
        Some(GraphPlace {
            module,
            input,
            count: u64::from(count),
        })
    };
    match kind {
        WorkKind::SocialSchedule { .. } => one("social", Some(("social", CONTENT_PACKAGE))),
        WorkKind::ContentArea { .. } => one("content", Some(("content", OLAY))),
        WorkKind::ContentMaterialRequest { .. } => one("content", Some(("content", MATERIAL))),
        WorkKind::ReplyDue { .. } | WorkKind::AnswerDeadline { .. } => {
            one("inbox", Some(("inbox", ENGAGEMENT)))
        }
        WorkKind::Community(w) => many("inbox", None, w.count),
        WorkKind::UnprocessedMessages { count } => {
            many("inbox", Some(("inbox", ENGAGEMENT)), *count)
        }
        WorkKind::ProspectsToPromote { count } => many("prospects", Some(("inbox", LEAD)), *count),
        WorkKind::PromotedNotContacted { count } => {
            many("outreach", Some(("outreach", LEAD)), *count)
        }
        WorkKind::ProspectsToScore { count } => many("prospects", None, *count),
        WorkKind::CallsDue { count, .. } => many("calls", None, *count),
        WorkKind::OwnerlessJourneys { count, .. } | WorkKind::AssignmentStalled { count } => {
            many("inbox", None, *count)
        }
        WorkKind::PersonalizationDue { count, .. } => many("outreach", None, *count),
        WorkKind::ReopenQuestion { .. }
        | WorkKind::MergeSuggested { .. }
        | WorkKind::ApproveReply { .. }
        | WorkKind::TaskDue { .. } => one("inbox", None),
        WorkKind::KnowledgeEmpty
        | WorkKind::KnowledgeDerive { .. }
        | WorkKind::KnowledgeNote { .. }
        | WorkKind::KnowledgeProposal { .. } => one("strategy", None),
        WorkKind::ResearchDue { .. } => one("prospects", None),
        WorkKind::CampaignBlocked { .. } | WorkKind::CampaignApproval { .. } => {
            one("outreach", None)
        }
        WorkKind::VoiceBridgeOffline { .. } => one("calls", None),
        WorkKind::StudioSlot { .. }
        | WorkKind::StudioApproval { .. }
        | WorkKind::StudioBudgetMove { .. }
        | WorkKind::StudioShootRequest { .. }
        | WorkKind::StudioMaterialAnalysis { .. }
        | WorkKind::StudioMaterialProduction { .. }
        | WorkKind::StudioPostRequest { .. }
        | WorkKind::StudioModelsDeclare
        | WorkKind::ContentStepApproval { .. }
        | WorkKind::ContentEditConflict { .. }
        | WorkKind::ContentAreaHeld { .. }
        | WorkKind::IdeasPlanAhead(_)
        | WorkKind::IdeasBoard(_)
        | WorkKind::IdeasHookScore { .. }
        | WorkKind::IdeasOffer { .. }
        | WorkKind::ReviewDue(_)
        | WorkKind::SocialFinalCheck(_)
        | WorkKind::AdsCampaignPlan { .. }
        | WorkKind::AdsBoost(_)
        | WorkKind::AdsCampaignReview { .. }
        | WorkKind::AdsCampaignProposal { .. }
        | WorkKind::AdsCampaignHeld { .. } => work_module(kind).and_then(|m| one(m, None)),
        WorkKind::EnableComments { .. }
        | WorkKind::VerifyCapability { .. }
        | WorkKind::DeclareFirstCapability
        | WorkKind::ConnectConnector { .. }
        | WorkKind::ReconnectConnector { .. }
        | WorkKind::InboundEvents { .. }
        | WorkKind::PhoneOffline { .. }
        | WorkKind::SalesThanks { .. }
        | WorkKind::SalesOrder(_)
        | WorkKind::ShowcaseQuotes { .. }
        | WorkKind::ShowcaseReviews { .. }
        | WorkKind::FlowInbox { .. }
        | WorkKind::ServiceCalls { .. } => None,
    }
}

/// Whom something that waits waits for, so a person sees their own work apart from the rest
/// (`flow::Waits`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitsFor {
    /// A person decides, answers or does it by hand.
    Person,
    /// An agent takes it by itself.
    Agent,
    /// Nobody has to do anything: a stock to draw from, or what moves on by itself.
    List,
}

/// Whom an item waits for. A customer's message waits for whoever `for_person` says reads the
/// list: a person sees only the conversations a person holds.
pub(crate) fn waits_for(kind: &WorkKind, for_person: bool) -> WaitsFor {
    match kind {
        WorkKind::ReplyDue { .. } | WorkKind::AnswerDeadline { .. } if for_person => {
            WaitsFor::Person
        }
        WorkKind::Community(w) if w.task.for_person() => WaitsFor::Person,
        WorkKind::StudioApproval { .. }
        | WorkKind::StudioShootRequest { .. }
        | WorkKind::ContentStepApproval { .. }
        | WorkKind::ContentEditConflict { .. }
        | WorkKind::ContentMaterialRequest { .. }
        | WorkKind::ContentAreaHeld { .. }
        | WorkKind::IdeasOffer { .. }
        | WorkKind::ShowcaseQuotes { .. }
        | WorkKind::ShowcaseReviews { .. }
        | WorkKind::AdsCampaignProposal { .. }
        | WorkKind::AdsCampaignHeld { .. }
        | WorkKind::ReopenQuestion { .. }
        | WorkKind::MergeSuggested { .. }
        | WorkKind::ApproveReply { .. }
        | WorkKind::EnableComments { .. }
        | WorkKind::TaskDue { .. }
        | WorkKind::KnowledgeEmpty
        | WorkKind::KnowledgeProposal { .. }
        | WorkKind::DeclareFirstCapability
        | WorkKind::ConnectConnector { .. }
        | WorkKind::ReconnectConnector { .. }
        | WorkKind::VoiceBridgeOffline { .. }
        | WorkKind::PhoneOffline { .. }
        | WorkKind::UnprocessedMessages { .. }
        | WorkKind::OwnerlessJourneys { .. }
        | WorkKind::AssignmentStalled { .. }
        | WorkKind::CampaignBlocked { .. }
        | WorkKind::CampaignApproval { .. } => WaitsFor::Person,
        WorkKind::ProspectsToPromote { .. } => WaitsFor::List,
        WorkKind::ReplyDue { .. }
        | WorkKind::AnswerDeadline { .. }
        | WorkKind::Community(_)
        | WorkKind::StudioSlot { .. }
        | WorkKind::StudioBudgetMove { .. }
        | WorkKind::StudioMaterialAnalysis { .. }
        | WorkKind::StudioMaterialProduction { .. }
        | WorkKind::StudioModelsDeclare
        | WorkKind::StudioPostRequest { .. }
        | WorkKind::ContentArea { .. }
        | WorkKind::IdeasPlanAhead(_)
        | WorkKind::IdeasBoard(_)
        | WorkKind::IdeasHookScore { .. }
        | WorkKind::ReviewDue(_)
        | WorkKind::SocialSchedule { .. }
        | WorkKind::SocialFinalCheck(_)
        | WorkKind::AdsCampaignPlan { .. }
        | WorkKind::AdsCampaignReview { .. }
        | WorkKind::AdsBoost(_)
        | WorkKind::KnowledgeDerive { .. }
        | WorkKind::KnowledgeNote { .. }
        | WorkKind::VerifyCapability { .. }
        | WorkKind::InboundEvents { .. }
        | WorkKind::ResearchDue { .. }
        | WorkKind::ProspectsToScore { .. }
        | WorkKind::PromotedNotContacted { .. }
        | WorkKind::PersonalizationDue { .. }
        | WorkKind::FlowInbox { .. }
        | WorkKind::ServiceCalls { .. }
        | WorkKind::SalesThanks { .. }
        | WorkKind::SalesOrder(_)
        | WorkKind::CallsDue { .. } => WaitsFor::Agent,
    }
}

/// What an item counts, so a person reads "7 messages" and not "7": one word per kind of thing,
/// which the panel words in its own language (`flow::Waits`).
pub(crate) fn waiting_unit(kind: &WorkKind) -> &'static str {
    match kind {
        WorkKind::ReplyDue { comment: true, .. } | WorkKind::AnswerDeadline { .. } => "comment",
        WorkKind::Community(w) if w.task == super::inbox::community::CommunityTask::Label => {
            "comment"
        }
        WorkKind::ReplyDue { .. }
        | WorkKind::UnprocessedMessages { .. }
        | WorkKind::PersonalizationDue { .. } => "message",
        WorkKind::ApproveReply { .. } | WorkKind::ContentStepApproval { .. } => "approval",
        WorkKind::TaskDue { .. } => "task",
        WorkKind::OwnerlessJourneys { .. }
        | WorkKind::AssignmentStalled { .. }
        | WorkKind::ReopenQuestion { .. }
        | WorkKind::SalesThanks { .. }
        | WorkKind::CallsDue { .. }
        | WorkKind::MergeSuggested { .. } => "person",
        WorkKind::SalesOrder(_) => "order",
        WorkKind::ProspectsToScore { .. }
        | WorkKind::ProspectsToPromote { .. }
        | WorkKind::PromotedNotContacted { .. } => "lead",
        WorkKind::ResearchDue { .. } => "research",
        WorkKind::ContentArea { .. }
        | WorkKind::IdeasPlanAhead(_)
        | WorkKind::IdeasHookScore { .. }
        | WorkKind::ContentAreaHeld { .. }
        | WorkKind::ContentEditConflict { .. } => "content",
        WorkKind::ContentMaterialRequest { .. }
        | WorkKind::StudioShootRequest { .. }
        | WorkKind::StudioMaterialAnalysis { .. }
        | WorkKind::StudioMaterialProduction { .. } => "file",
        WorkKind::SocialSchedule { .. }
        | WorkKind::SocialFinalCheck(_)
        | WorkKind::StudioSlot { .. }
        | WorkKind::StudioPostRequest { .. }
        | WorkKind::StudioApproval {
            target: crate::ports::studio::ApprovalTarget::Slot(_),
        } => "post",
        WorkKind::CampaignBlocked { .. }
        | WorkKind::CampaignApproval { .. }
        | WorkKind::AdsCampaignPlan { .. }
        | WorkKind::AdsBoost(_)
        | WorkKind::AdsCampaignReview { .. }
        | WorkKind::AdsCampaignProposal { .. }
        | WorkKind::AdsCampaignHeld { .. }
        | WorkKind::IdeasOffer { .. } => "campaign",
        WorkKind::KnowledgeNote { .. } => "note",
        WorkKind::KnowledgeProposal { .. } => "proposal",
        _ => "job",
    }
}

impl WorkKind {
    /// The use case that clears the item (the first step of it, for a consultation or a
    /// connection): an item is listed only while the workspace's status lets it run.
    pub fn cleared_by(&self) -> &'static str {
        match self {
            WorkKind::StudioSlot { .. } => "studio.slot_get",
            WorkKind::StudioApproval { .. } => "studio.approve",
            WorkKind::StudioBudgetMove { .. } => "studio.pending",
            WorkKind::StudioShootRequest { .. } => "studio.shoot_list",
            WorkKind::StudioMaterialAnalysis { .. } => "studio.material_analysis_claim",
            WorkKind::ContentArea { .. } => "content.area_claim",
            WorkKind::StudioModelsDeclare => "content.models_declare",
            WorkKind::ContentStepApproval { .. } => "content.step_approve",
            WorkKind::ContentEditConflict { .. } => "content.edit_command",
            WorkKind::ContentMaterialRequest { .. } => "studio.project_request_update",
            WorkKind::ContentAreaHeld { .. } => "content.area_redo",
            WorkKind::IdeasPlanAhead(_) => "ideas.propose",
            WorkKind::IdeasBoard(_) => "ideas.board_put",
            WorkKind::IdeasHookScore { .. } => "ideas.hook_score",
            WorkKind::IdeasOffer { .. } => "ideas.board_decide",
            WorkKind::ShowcaseQuotes { .. } => "showcase.quote_answer",
            WorkKind::ShowcaseReviews { .. } => "showcase.review",
            WorkKind::ReviewDue(_) => "results.review_write",
            WorkKind::SocialSchedule { .. } => "social.version_schedule",
            WorkKind::SocialFinalCheck(_) => "social.post_check",
            WorkKind::AdsCampaignPlan { .. } => "ads.campaign_claim",
            WorkKind::AdsCampaignReview { .. } => "ads.campaign_move",
            WorkKind::AdsBoost(_) => "ads.campaign_propose",
            WorkKind::AdsCampaignProposal { .. } => "ads.campaign_approve",
            WorkKind::AdsCampaignHeld { .. } => "ads.campaign_end",
            WorkKind::StudioMaterialProduction { .. } => "studio.material_production_claim",
            WorkKind::StudioPostRequest { .. } => "studio.posts_propose",
            WorkKind::SalesThanks { .. } => "sales.order_thanks",
            WorkKind::SalesOrder(_) => "sales.order_move",
            WorkKind::CallsDue { .. } => "calls.next",
            WorkKind::ReplyDue { .. } => "inbox.reply",
            WorkKind::ReopenQuestion { .. } => "inbox.events.report",
            WorkKind::MergeSuggested { .. } => "inbox.merges.apply",
            WorkKind::AnswerDeadline { .. } => "inbox.reply",
            WorkKind::ApproveReply { .. } => "inbox.public.approve",
            WorkKind::EnableComments { .. } => "connector.reconnect",
            WorkKind::TaskDue { .. } => "inbox.tasks.complete",
            WorkKind::KnowledgeEmpty => "strategy.card_update",
            WorkKind::KnowledgeDerive { .. } => "strategy.frame_apply",
            WorkKind::KnowledgeNote { .. } => "strategy.note_claim",
            WorkKind::KnowledgeProposal { .. } => "strategy.proposal_accept",
            WorkKind::VerifyCapability { .. } => "capability.verify",
            WorkKind::DeclareFirstCapability => "capability.declare",
            WorkKind::ConnectConnector { .. } => "connector.start_oauth",
            WorkKind::ReconnectConnector { .. } => "connector.reconnect",
            WorkKind::InboundEvents { .. } => "events.ack",
            WorkKind::UnprocessedMessages { .. } => "events.list",
            WorkKind::VoiceBridgeOffline { .. } => "calls.bridge.register",
            WorkKind::PhoneOffline { .. } => "devices.bridge.register",
            WorkKind::ResearchDue { .. } => "prospects.create",
            WorkKind::ProspectsToScore { .. } => "prospects.score",
            WorkKind::ProspectsToPromote { .. } => "prospects.promote",
            WorkKind::OwnerlessJourneys { .. } | WorkKind::AssignmentStalled { .. } => {
                "inbox.journeys.assign_owner"
            }
            WorkKind::PersonalizationDue { .. } => "outreach.personalize",
            WorkKind::CampaignBlocked { .. } => "outreach.campaigns_control",
            WorkKind::CampaignApproval { .. } => "outreach.campaigns_approve",
            WorkKind::PromotedNotContacted { .. } => "outreach.enroll",
            WorkKind::FlowInbox { .. } => "flow.ack",
            WorkKind::ServiceCalls { .. } => "flow.service_answer",
            WorkKind::Community(w) => w.task.cleared_by(),
        }
    }
}

/// The workspace's agent check-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct AgentState {
    /// The latest sight of any of the workspace's agent connections; `None` when none has ever
    /// connected.
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_seen_at: Option<OffsetDateTime>,
    /// How often an agent is expected to check in.
    pub interval_minutes: u32,
    /// No agent connected, or none within the interval (see [`agents::overdue`]).
    pub overdue: bool,
}

// ---------------------------------------------------------------------------------------------
// Use cases
// ---------------------------------------------------------------------------------------------

/// What to do about a conversation whose channel takes no answer now (`closed`).
const CLOSED_HINT: &str = "The channel takes no answer now (closed says why), so \
     jeeta_inbox_reply would be refused. Read jeeta_inbox_context: reply.ways names what still \
     reaches the customer (the workspace's phone with jeeta_devices_chat_send, another \
     conversation). After a phone send, unless the message shows in the conversation, note it with \
     jeeta_inbox_notes_add and close it with jeeta_inbox_close, so it is not sent twice. With no \
     way left, leave it: it opens again when they write.";
/// The same, for a reply held for approval.
const CLOSED_DRAFT_HINT: &str = "The channel takes no answer now (closed says why), so approving \
     the held reply would be refused. jeeta_inbox_conversations_get names in reply.ways what \
     still reaches the customer; send it there, then discard the draft.";

/// What is pending for the workspace at `ctx.now`, as the caller sees it (each item only to a
/// caller who can clear it). Needs `workspace.read`.
pub async fn pending(deps: &Deps, ctx: &Ctx) -> Result<PendingOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    pending_as_seen(deps, ctx, None, None).await
}

/// [`pending`] for the map, which has counted what waits between modules (`flow::inbox_counts`)
/// for itself: counted once.
pub(crate) async fn pending_on_map(
    deps: &Deps,
    ctx: &Ctx,
    inbox_counts: &[(String, Vec<WaitingCount>)],
) -> Result<OnMap, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let own = pending_as_seen(deps, ctx, None, Some(inbox_counts)).await?;
    let mut for_agents = Vec::new();
    if let Actor::Human { user_id } = ctx.actor {
        let agent = any_agent(ctx, user_id);
        let agents = pending_as_seen(deps, &agent, None, Some(inbox_counts)).await?;
        for_agents.extend(agents.items.into_iter().map(|i| i.kind).filter(|kind| {
            waits_for(kind, false) == WaitsFor::Agent && !own.items.iter().any(|i| i.kind == *kind)
        }));
    }
    Ok(OnMap {
        items: own.items,
        for_agents,
    })
}

/// [`pending_on_map`]'s answer.
pub(crate) struct OnMap {
    /// The caller's own list.
    pub items: Vec<WorkItem>,
    /// For a person: what an agent would be offered with their permissions and they are not.
    pub for_agents: Vec<WorkKind>,
}

/// The person `user_id` of `ctx` as any agent of theirs: no connection of its own (the nil id, which
/// no connection has), so no seat narrows what it is offered ([`OfferedWork`]).
fn any_agent(ctx: &Ctx, user_id: jt_tenancy::UserId) -> Ctx {
    let connection_id = AgentConnectionId::from(uuid::Uuid::nil());
    Ctx {
        actor: Actor::Agent {
            connection_id,
            user_id,
        },
        agent_connection_id: Some(connection_id),
        ..ctx.clone()
    }
}

/// [`pending`], with `seen_now` (the time a checking-in caller is seen at, if any) counted among
/// the connections' sightings. Opens its bundles one after another, never two at once.
async fn pending_as_seen(
    deps: &Deps,
    ctx: &Ctx,
    seen_now: Option<OffsetDateTime>,
    inbox_counts: Option<&[(String, Vec<WaitingCount>)]>,
) -> Result<PendingOut, AppError> {
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    // The frame and the knowledge base. Reading never seeds (seeding archives an older routine's
    // draft, design §5.4): before the seed, the knowledge base is empty exactly when no frame
    // exists (the seed gives cards text only from an approved version, §4.3.1).
    let frame = repos.strategy().current_approved().await?;
    let settings = repos.knowledge().settings().await?;
    let knowledge = {
        let empty = match &settings {
            Some(_) => jt_knowledge::is_empty(&repos.knowledge().cards().await?),
            None => frame.is_none(),
        };
        let mut derive_due = Vec::new();
        // Nothing to derive while no card has text: the frame in force is the fallbacks'.
        if let (Some(s), Some(_), false) = (&settings, &frame, empty) {
            if s.posting_due() {
                derive_due.push(DerivePart::Posting);
            }
            if s.prospecting_due() {
                derive_due.push(DerivePart::Prospecting);
            }
        }
        KnowledgeState {
            empty,
            revision: settings.as_ref().map_or(0, |s| s.revision),
            frame: frame.as_ref().map(|v| v.number),
            derive_due,
        }
    };
    let capabilities: Vec<CapabilityOut> = repos
        .capabilities()
        .list(CapabilityFilter::default())
        .await?
        .into_iter()
        .map(|c| CapabilityOut::at(c, ctx.now))
        .collect();
    let agent = agent_state(repos.as_mut(), ctx.now, seen_now).await?;
    let status = repos.workspace().get().await?.status;
    let actionable = |kind: &WorkKind| status_exemption(kind.cleared_by()).allows(status);
    // Only who may acknowledge the events is asked to handle them, and only while they can be.
    let inbound = if ctx.permissions.contains(&events::ACK_PERMISSION)
        && actionable(&WorkKind::InboundEvents { count: 0 })
    {
        repos
            .inbound_events()
            .count_pending(INBOUND_EVENTS_COUNT_CAP)
            .await?
    } else {
        0
    };
    let inbox = if ctx.permissions.contains(&Permission::InboxWork)
        && status_exemption("inbox.pending").allows(status)
    {
        Some(super::inbox::context::pending_in(deps, repos.as_mut(), ctx).await?)
    } else {
        None
    };
    let community = if ctx.permissions.contains(&Permission::InboxWork)
        && status_exemption("inbox.pending").allows(status)
    {
        let comments_on = capabilities.iter().any(|c| {
            c.capability.status != jt_capability::StoredStatus::Retired
                && super::inbox::public::comments_enabled(deps.apps.as_ref(), &c.capability)
        });
        super::inbox::community::work::pending_in(repos.as_mut(), ctx, comments_on).await?
    } else {
        Vec::new()
    };
    let studio = if [
        Permission::SocialWork,
        Permission::SocialManage,
        Permission::AdsWork,
        Permission::AdsManage,
    ]
    .iter()
    .any(|p| ctx.permissions.contains(p))
        && status_exemption("studio.pending").allows(status)
        && frame.is_some()
    {
        Some(super::studio::work::pending_in(repos.as_mut(), ctx).await?)
    } else {
        None
    };
    // The pool's work, for who works it, while the frame has prospecting on.
    let pool = if ctx.permissions.contains(&Permission::ProspectsWork)
        && status_exemption("prospects.create").allows(status)
    {
        match &frame {
            Some(v) => Some(super::prospects::playbook::pending_in(repos.as_mut(), ctx, v).await?),
            None => None,
        }
    } else {
        None
    };
    // The knowledge base's own items (design §5.2), each only to a caller who can clear it.
    let knowledge_items = knowledge_items(repos.as_mut(), ctx, &knowledge).await?;
    // Customer messages the inbox could not process, for a person who manages it.
    let unprocessed = if matches!(ctx.actor, Actor::Human { .. })
        && ctx.permissions.contains(&Permission::InboxManage)
        && actionable(&WorkKind::UnprocessedMessages { count: 0 })
    {
        repos
            .consumption()
            .unprocessed_messages(super::inbox::consumer::CONSUMER, ctx.now)
            .await?
    } else {
        0
    };
    // Ownerless and stalled journeys, for who may assign them.
    let distribution = if ctx.permissions.contains(&Permission::InboxManage)
        && status_exemption("inbox.journeys.assign_owner").allows(status)
    {
        let max = repos
            .workspace_policy()
            .read()
            .await?
            .leads
            .distribution
            .max_reassignments;
        Some((
            repos.assignments().count_ownerless().await?,
            repos
                .assignments()
                .count_stalled(ctx.now, u32::from(max))
                .await?,
        ))
    } else {
        None
    };
    // Outreach's work, for who works it.
    let outreach = if ctx.permissions.contains(&Permission::OutreachWork)
        && status_exemption("outreach.enroll").allows(status)
    {
        Some(super::outreach::work::pending_in(deps, repos.as_mut(), ctx).await?)
    } else {
        None
    };
    let shoots: Vec<jt_studio::ShootRequest> =
        if ctx.permissions.contains(&Permission::MaterialsWork)
            && status_exemption("studio.shoot_list").allows(status)
        {
            repos
                .studio_materials()
                .list_shoot_requests()
                .await?
                .into_iter()
                .filter(|q| q.status == jt_studio::ShootStatus::Open)
                .collect()
        } else {
            Vec::new()
        };
    // Analysis has no server worker: only an external agent with materials.work can clear it.
    // A live lease belongs to its claimant; expired leases become visible again at check-in.
    let mut analyses = Vec::new();
    if ctx.permissions.contains(&Permission::MaterialsWork)
        && status_exemption("studio.material_analysis_claim").allows(status)
    {
        let records: std::collections::BTreeMap<_, _> = repos
            .studio_materials()
            .list_intelligence()
            .await?
            .into_iter()
            .map(|row| (row.material_id, row))
            .collect();
        for material in repos.studio_materials().list_materials().await? {
            // A composed material is created analysed (`studio.post_render`): never work.
            if material.erased_at.is_none()
                && material.composition.is_none()
                && records
                    .get(&material.id)
                    .is_none_or(|row| row.claimable(ctx.now))
            {
                let unfiled = material.is_unfiled();
                analyses.push(WorkItem {
                    kind: WorkKind::StudioMaterialAnalysis { material_id: material.id, expected_revision: material.revision, unfiled },
                    priority: 2,
                    hint: if unfiled { UNFILED_ANALYSIS_HINT.into() } else { "Claim this material with jeeta_studio_material_analysis_claim at expected_revision and inspect the actual short-lived preview with your own tools. Read jeeta_strategy_knowledge_get (products_prices, who_we_are) and jeeta_studio_material_intelligence_list to reuse existing groups and labels. Look for every face, name, child, client logo and corporate reference and mark each in depicts, then send sensitive_checked true: a person's own upload becomes shareable by itself only when you checked and found none. Judge the quality of what you see, not of what was intended: publishable only for a sharp, natural file the owner would be proud to show, unusable for deformed or melted shapes, garbled text, a blurry or stuttering picture or an artificial look, needs_crop for empty or blurred bars around the picture. Never infer capture or event dates from upload time; leave uncertain facts unknown. Complete or fail with your claim_token; never infer share permission or overwrite manual edits. A person's upload may wake you; otherwise poll jeeta_work_checkin on your own schedule.".into() },
                });
            }
        }
    }
    let mut productions = Vec::new();
    if ctx.permissions.contains(&Permission::ContentWork)
        && status_exemption("studio.material_production_claim").allows(status)
    {
        for row in repos.studio_productions().list_productions().await? {
            if row.claimable(ctx.now) {
                productions.push(WorkItem {
                    kind: WorkKind::StudioMaterialProduction { production_id: row.production.id, expected_revision: row.production.revision },
                    priority: 2,
                    hint: "Read jeeta_studio_material_production_list, claim this request at expected_revision, and inspect each source with jeeta_studio_material_preview. Use your own image/video tools; upload a new distinct file and add it as ai_generated material, then complete with your claim_token and output_material_id, or fail with a bounded error_code. Sources' people and privacy restrictions remain attached; a human must approve output share permission. This server does not generate media; a person's request may wake you, otherwise poll jeeta_work_checkin.".into(),
                });
            }
        }
    }
    // Production areas (design 2026-11-10 §6): the agent's is an area whose start time has come;
    // a person's are the captures an agent asked for and the areas an agent could not finish.
    let mut projects = Vec::new();
    if ctx.permissions.contains(&Permission::ContentWork)
        || ctx.permissions.contains(&Permission::ContentManage)
    {
        use crate::ports::production_projects::{AreaState, RequestStatus};
        let agent = ctx.agent_connection_id.is_some();
        let person = materials::library::person(ctx).is_some();
        let work = ctx.permissions.contains(&Permission::ContentWork);
        let manage = ctx.permissions.contains(&Permission::ContentManage);
        // What the studio's summaries share, read once for every area offered (§14.1), and only
        // when one is, in a bundle of its own: a summary that cannot be made (even by a failed
        // query, which spoils its bundle) leaves `studio` out, never the item or the list.
        let mut facts: Option<
            Option<(
                Box<dyn crate::ports::TenantRepos>,
                super::content::studio::SummaryFacts,
            )>,
        > = None;
        let areas = repos
            .studio_projects()
            .list_areas(false, None, None)
            .await?;
        // The person's studio items (design 2026-11-29 §10.5) read the areas' edit documents once.
        let mut conflicts = std::collections::BTreeMap::new();
        if person && manage {
            let ids: Vec<uuid::Uuid> = areas.iter().map(|p| p.id).collect();
            for chunk in ids.chunks(crate::ports::studio_edits::MAX_EDITS_READ) {
                for (project, id, count) in repos.studio_edits().conflict_counts(chunk).await? {
                    if count > 0 {
                        conflicts.insert(project, id);
                    }
                }
            }
        }
        for p in areas {
            if person && manage {
                if let Some(node) = p.studio.as_ref().and_then(|s| s.gate()) {
                    projects.push(WorkItem {
                        kind: WorkKind::ContentStepApproval {
                            project_id: p.id,
                            node: node.to_owned(),
                        },
                        priority: 2,
                        hint: "A step the agent did waits for your approval in the content's \
                               studio (Approve this step), or say what should change."
                            .into(),
                    });
                }
                if let Some(edit_id) = conflicts.get(&p.id) {
                    projects.push(WorkItem {
                        kind: WorkKind::ContentEditConflict {
                            project_id: p.id,
                            edit_id: *edit_id,
                        },
                        priority: 2,
                        hint: "The agent rewrote the edit and some of your changes no longer \
                               find their place: keep or drop each in the content's studio."
                            .into(),
                    });
                }
            }
            // No area is offered before the first frame: its delivery could not be accepted.
            if agent && work && frame.is_some() && p.needs_agent(ctx.now) {
                if facts.is_none() {
                    facts = Some(match deps.uow.tenant(ctx.workspace_id).await {
                        Ok(mut sr) => super::content::studio::SummaryFacts::read(sr.as_mut())
                            .await
                            .ok()
                            .map(|f| (sr, f)),
                        Err(_) => None,
                    });
                }
                let mut studio = None;
                if let Some(Some((sr, f))) = facts.as_mut() {
                    match super::content::studio::summary(sr.as_mut(), ctx, f, &p).await {
                        Ok(s) => studio = Some(Box::new(s)),
                        // Its bundle may be spoilt: no more summaries in this list.
                        Err(_) => facts = Some(None),
                    }
                }
                projects.push(WorkItem {
                    kind: WorkKind::ContentArea {
                        project_id: p.id,
                        expected_revision: p.revision,
                        redo_note: p
                            .redo
                            .as_ref()
                            .map(|r| r.note.clone())
                            .filter(|n| !n.is_empty()),
                        studio,
                    },
                    priority: 3,
                    hint: CONTENT_AREA_HINT.into(),
                });
            }
            if person && work {
                for q in p
                    .requests
                    .iter()
                    .filter(|q| q.status == RequestStatus::Open)
                {
                    projects.push(WorkItem {
                        kind: WorkKind::ContentMaterialRequest {
                            project_id: p.id,
                            request_id: q.id,
                        },
                        priority: 2,
                        hint: "An agent asked for a real photo or video for this production \
                               area. Upload it to the library, give its share permission, and \
                               answer the request with it (jeeta_studio_project_request_update, \
                               status done and the material's id): the area goes back to the \
                               agent by itself."
                            .into(),
                    });
                }
            }
            if person && manage && p.state(ctx.now) == AreaState::Held {
                projects.push(WorkItem {
                    kind: WorkKind::ContentAreaHeld { project_id: p.id },
                    priority: 1,
                    hint: "The agent's delivery was refused, or the agent gave the area back, three \
                           times in a row, and the area is held. Open it in the content module, and send it back with a note \
                           saying what to change, or archive it."
                        .into(),
                });
            }
        }
    }
    // An agent key that may produce contents and never said which generation models it calls
    // (design 2026-11-29 §9.2): an empty declaration answers it too.
    if let Some(connection) = ctx.agent_connection_id
        && ctx.permissions.contains(&Permission::ContentWork)
        && let Some(key) = repos
            .agent_connections()
            .find(connection)
            .await?
            .map(|c| c.api_key_id)
        && !super::content::studio::models::declared(repos.as_mut(), key).await?
    {
        projects.push(WorkItem {
            kind: WorkKind::StudioModelsDeclare,
            priority: 3,
            hint: "Optional, once: if you call generation models (video, image, voice, music), \
                   list them with jeeta_content_models_declare so the person can choose defaults; \
                   if you call none, send an empty list. Nothing else waits on it."
                .into(),
        });
    }
    // Finished versions that wait for a time, for the agent that plans posts. One with no
    // account that could take it is not work: nothing the agent does would clear it.
    let mut waiting = Vec::new();
    if ctx.agent_connection_id.is_some()
        && ctx.permissions.contains(&Permission::SocialWork)
        && status_exemption("social.version_schedule").allows(status)
        && frame.is_some()
    {
        for package in super::social::schedule::waiting(deps, repos.as_mut(), ctx.now).await? {
            for v in package.versions.iter().filter(|v| !v.accounts.is_empty()) {
                waiting.push(WorkItem {
                    kind: WorkKind::SocialSchedule {
                        project_id: package.project_id,
                        version_id: v.version_id,
                    },
                    priority: 2,
                    hint: SOCIAL_SCHEDULE_HINT.into(),
                });
            }
        }
    }
    // Scheduled posts, looked at once more by whoever comes after their maker.
    if ctx.agent_connection_id.is_some()
        && ctx.permissions.contains(&Permission::SocialWork)
        && status_exemption("social.post_check").allows(status)
        && frame.is_some()
    {
        for check in super::social::final_check::due(repos.as_mut(), ctx.now).await? {
            let hint = match check.day {
                true => DAY_CHECK_HINT,
                false => FINAL_CHECK_HINT,
            };
            waiting.push(WorkItem {
                kind: WorkKind::SocialFinalCheck(check),
                priority: 2,
                hint: hint.into(),
            });
        }
        for check in super::social::final_check::published(repos.as_mut(), ctx.now).await? {
            waiting.push(WorkItem {
                kind: WorkKind::SocialFinalCheck(check),
                priority: 2,
                hint: PUBLISHED_CHECK_HINT.into(),
            });
        }
    }
    // Customers whose order is done, for the agent that writes to them.
    if ctx.agent_connection_id.is_some()
        && ctx.permissions.contains(&Permission::InboxWork)
        && status_exemption("sales.order_thanks").allows(status)
    {
        for due in super::aftercare::due(repos.as_mut(), ctx.now).await? {
            waiting.push(WorkItem {
                kind: WorkKind::SalesThanks {
                    order_id: due.order_id,
                    conversation_id: due.conversation_id,
                    answered: due.answered,
                },
                priority: 3,
                hint: if due.answered {
                    THANKS_ANSWER_HINT
                } else {
                    THANKS_ASK_HINT
                }
                .into(),
            });
        }
    }
    // Orders that can go on or were left lying, for the agent that follows them.
    if ctx.agent_connection_id.is_some()
        && ctx.permissions.contains(&Permission::InboxWork)
        && status_exemption("sales.order_move").allows(status)
    {
        for due in super::order_work::due(repos.as_mut(), ctx.now).await? {
            waiting.push(WorkItem {
                priority: if due.settled { 2 } else { 3 },
                hint: match (due.settled, due.blocked_by) {
                    (true, _) => ORDER_SETTLED_HINT,
                    (false, Some(_)) => ORDER_HELD_HINT,
                    (false, None) => ORDER_QUIET_HINT,
                }
                .into(),
                kind: WorkKind::SalesOrder(due),
            });
        }
    }
    // People to call, for an agent whose calls a voice bridge can carry now.
    let bridges: Vec<&Capability> = capabilities
        .iter()
        .filter(|c| {
            c.capability.kind_key == VOICE_BRIDGE_KIND
                && c.effective_status == EffectiveStatus::Verified
        })
        .map(|c| &c.capability)
        .collect();
    if ctx.agent_connection_id.is_some()
        && !bridges.is_empty()
        && ctx.permissions.contains(&Permission::CallsWork)
        && status_exemption("calls.next").allows(status)
    {
        let (count, queues) = super::calls::queue::due_for(repos.as_mut(), ctx, &bridges).await?;
        if count > 0 {
            waiting.push(WorkItem {
                kind: WorkKind::CallsDue { count, queues },
                priority: 2,
                hint: CALLS_DUE_HINT.into(),
            });
        }
    }
    // The weeks ahead, for the agent that plans them.
    if ctx.agent_connection_id.is_some()
        && super::ideas::READ
            .iter()
            .any(|p| ctx.permissions.contains(p))
        && status_exemption("ideas.propose").allows(status)
        && let Some(frame) = &frame
    {
        let ahead = social::outlook::read(deps, repos.as_mut(), frame, ctx.now).await?;
        for job in social::outlook::jobs(jt_studio::istanbul_day(ctx.now), ahead) {
            waiting.push(WorkItem {
                hint: plan_hint(&job),
                kind: WorkKind::IdeasPlanAhead(job),
                priority: 3,
            });
        }
        let needs = super::board::needs(repos.as_mut(), ctx.now).await?;
        for job in super::board::jobs(needs, ctx.now) {
            waiting.push(WorkItem {
                hint: board_hint(&job),
                kind: WorkKind::IdeasBoard(job),
                priority: 3,
            });
        }
        for idea_id in super::ideas::unscored(repos.as_mut(), ctx)
            .await?
            .into_iter()
            .take(MAX_HOOKS_TO_SCORE)
        {
            waiting.push(WorkItem {
                kind: WorkKind::IdeasHookScore { idea_id },
                priority: 3,
                hint: HOOK_HINT.into(),
            });
        }
    }
    // A campaign's offer, for the person who answers for it.
    if ctx.agent_connection_id.is_none()
        && matches!(ctx.actor, Actor::Human { .. })
        && ctx.permissions.contains(&Permission::ContentManage)
        && status_exemption("ideas.board_decide").allows(status)
    {
        use crate::ports::board::{BoardKind, BoardState};
        for c in repos
            .board()
            .list(Some(BoardKind::Campaign), false)
            .await?
            .into_iter()
            .filter(|c| c.state == BoardState::Waiting)
        {
            waiting.push(WorkItem {
                kind: WorkKind::IdeasOffer { record_id: c.id },
                priority: 2,
                hint: "A campaign that promises a discount or costs money waits for your yes in \
                       the ideas module; no post tells of it before."
                    .into(),
            });
        }
    }
    // The reports and the repeated checks whose day came.
    if ctx.agent_connection_id.is_some()
        && ctx.permissions.contains(&Permission::FlowWork)
        && status_exemption("results.review_write").allows(status)
    {
        // Only what this key can look at: a review it may not read the ground of is never written.
        let (reports, mut checks): (Vec<_>, Vec<_>) =
            super::results::reviews::due(repos.as_mut(), ctx.now)
                .await?
                .into_iter()
                .filter(|d| d.kind.needs().is_none_or(|p| ctx.permissions.contains(&p)))
                .partition(|d| d.kind.report);
        // Another check comes first every hour, and every day at the same hour: one that an
        // agent cannot finish does not keep the others from it.
        if !checks.is_empty() {
            let turn = ctx.now.unix_timestamp() / 86_400 + i64::from(ctx.now.hour());
            let first = usize::try_from(turn).unwrap_or(0) % checks.len();
            checks.rotate_left(first);
        }
        // A visit ends before a long list does: one review stands above the work that never runs
        // out. A report has its day; of the repeated checks one is enough for a while.
        let urgent = !reports.is_empty()
            || (!checks.is_empty()
                && super::results::reviews::last_written(repos.as_mut())
                    .await?
                    .is_none_or(|at| ctx.now - at >= REVIEW_REST));
        let dues = reports.into_iter().chain(checks);
        for (n, due) in dues.take(MAX_REVIEWS_DUE).enumerate() {
            waiting.push(WorkItem {
                kind: WorkKind::ReviewDue(due.into()),
                priority: if n == 0 && urgent { 2 } else { 3 },
                hint: REVIEW_HINT.into(),
            });
        }
    }
    // Ad campaigns: a plan or a daily look for the agent, a proposal or a held campaign for
    // the person who manages advertising.
    let mut campaigns = Vec::new();
    let ads_agent =
        ctx.agent_connection_id.is_some() && ctx.permissions.contains(&Permission::AdsWork);
    let ads_person = ctx.agent_connection_id.is_none()
        && matches!(ctx.actor, Actor::Human { .. })
        && ctx.permissions.contains(&Permission::AdsManage);
    if ads_agent || ads_person {
        use crate::ports::ads::{CampaignScope, CampaignState};
        for c in repos
            .ads()
            .list_campaigns(CampaignScope::Open, None)
            .await?
        {
            let id = c.id;
            match c.state_at(ctx.now) {
                state @ (CampaignState::Queued | CampaignState::Rejected)
                    if ads_agent && c.needs_agent(ctx.now) && frame.is_some() =>
                {
                    let rejected = (state == CampaignState::Rejected)
                        .then(|| c.clone().present(ctx.now).state.and_then(|s| s.note))
                        .flatten();
                    campaigns.push(WorkItem {
                        kind: WorkKind::AdsCampaignPlan {
                            campaign_id: id,
                            expected_revision: c.revision,
                            rejected,
                        },
                        priority: 2,
                        hint: ADS_PLAN_HINT.into(),
                    });
                }
                CampaignState::Live if ads_agent && frame.is_some() => {
                    let looked = c
                        .moves
                        .last()
                        .is_some_and(|m| ctx.now - m.at < time::Duration::hours(24));
                    if !looked {
                        campaigns.push(WorkItem {
                            kind: WorkKind::AdsCampaignReview { campaign_id: id },
                            priority: 3,
                            hint: ADS_REVIEW_HINT.into(),
                        });
                    }
                }
                CampaignState::Proposed if ads_person => campaigns.push(WorkItem {
                    kind: WorkKind::AdsCampaignProposal { campaign_id: id },
                    priority: 2,
                    hint: "An agent proposed an ad campaign. Read why and what it would cost, \
                           then approve or decline it in the ads module; it closes by itself \
                           seven days after it was proposed."
                        .into(),
                }),
                CampaignState::Held if ads_person => campaigns.push(WorkItem {
                    kind: WorkKind::AdsCampaignHeld { campaign_id: id },
                    priority: 1,
                    hint: "An ad campaign waits for you: its plan was refused three times, or \
                           the ad platform refused its build. Open it in the ads module to see \
                           why; end it, or change what blocks it."
                        .into(),
                }),
                _ => {}
            }
        }
    }
    if ads_agent
        && frame.is_some()
        && let Some(post) = super::ads::report::good_post(repos.as_mut(), ctx.now).await?
        && repos
            .budget()
            .list_items()
            .await?
            .iter()
            .any(|i| i.general && i.retired_at.is_none())
    {
        campaigns.push(WorkItem {
            kind: WorkKind::AdsBoost(post),
            priority: 5,
            hint: ADS_BOOST_HINT.into(),
        });
    }
    let mut offered = std::collections::BTreeMap::new();
    let work = OfferedWork::read(repos.as_mut(), ctx).await?;
    let installed = work.installed();
    for module in ["content", "social", "ads", "materials", "ideas", "results"] {
        offered.insert(module, work.offers(module));
    }
    // A module's records in the graph: offered to a caller who can mark them, for a module whose
    // work is offered to it (an agent assigned elsewhere does not see another module's).
    let mut flow_items = Vec::new();
    if ctx.permissions.contains(&Permission::FlowWork) {
        let counted = match inbox_counts {
            Some(counted) => counted.to_vec(),
            None => super::flow::inbox_counts(repos.as_mut()).await?,
        };
        for (module_id, waiting) in counted {
            let count: u64 = waiting.iter().map(|w| w.count).sum();
            if count == 0 || !work.offers(&module_id) {
                continue;
            }
            let mut kinds: Vec<String> = waiting.into_iter().map(|w| w.kind).collect();
            kinds.sort();
            kinds.dedup();
            flow_items.push(WorkItem {
                kind: WorkKind::FlowInbox {
                    module_id,
                    count,
                    kinds,
                },
                priority: 3,
                hint: "Other modules put down records this module consumes. Read them with \
                       jeeta_flow_records (view inbox, this module_id), do the module's work \
                       with them (its workflow and brief: jeeta_modules_list), put down what it \
                       produces with jeeta_flow_emit (inputs: the records you used), and mark \
                       each record with jeeta_flow_ack (used or skipped)."
                    .into(),
            });
        }
        for (module_id, services, count) in
            super::services::waiting(repos.as_mut(), ctx.now).await?
        {
            if !work.offers(&module_id) {
                continue;
            }
            flow_items.push(WorkItem {
                kind: WorkKind::ServiceCalls {
                    module_id,
                    count,
                    services,
                },
                priority: 1,
                hint: "Somebody asked a service you answer and waits. Read the calls with \
                       jeeta_flow_jobs (view for_me): request is what is asked. Take one with \
                       jeeta_flow_service_answer (said accepted), tell how far a long one is \
                       (progress), and end it with done and the response in the service's type, \
                       or refused or failed with a note that says why. A call in state \
                       cancelling was called off: stop at once, spend nothing more on it, and \
                       say stopped."
                    .into(),
            });
        }
    }
    // Comments wait in the inbox along the line of whoever brought them.
    let comments_on = super::flow::hears_from(
        repos.as_mut(),
        super::modules::INBOX,
        super::flow::kind::ENGAGEMENT,
        super::inbox::public::WRITER,
    )
    .await?;
    // An agent seated on modules sees their work only (`usecases::seats`).
    let seats = super::seats::seats_of(repos.as_mut(), ctx).await?;
    drop(repos);

    let state = match &frame {
        Some(v) => StrategyState::Approved { number: v.number },
        None => StrategyState::Missing,
    };
    let mut items = knowledge_items;
    if let Some(p) = inbox {
        items.extend(p.ours.into_iter().map(|c| {
            let closed = p.closed.get(&c.id).cloned();
            WorkItem {
                // One nobody can answer on its channel stands behind those that can be.
                priority: if closed.is_some() { 3 } else { 2 },
                hint: if closed.is_some() {
                    CLOSED_HINT
                } else {
                    "Read jeeta_inbox_context and respond to the conversation."
                }
                .into(),
                kind: WorkKind::ReplyDue {
                    conversation_id: c.id,
                    comment: jt_inbox::public_channel_for_kind(&c.kind_key).is_some(),
                    closed,
                },
            }
        }));
        items.extend(p.reopen_questions.into_iter().map(|c| WorkItem {
            kind: WorkKind::ReopenQuestion {
                conversation_id: c.id,
            },
            priority: 2,
            hint: "Ask an owner or manager whether to reopen the lost journey.".into(),
        }));
        items.extend(p.merges.into_iter().map(|m| WorkItem {
            kind: WorkKind::MergeSuggested { merge_id: m.id },
            priority: 3,
            hint: "Ask an inbox manager to review the suggested merge.".into(),
        }));
        items.extend(p.tasks_due.into_iter().map(|t| WorkItem {
            kind: WorkKind::TaskDue { task_id: t.id },
            priority: 3,
            hint: "Complete the due journey task.".into(),
        }));
        // `public_due` is soonest deadline first.
        items.extend(
            p.public_due
                .into_iter()
                .filter(|_| comments_on)
                .filter_map(|d| {
                    let deadline = d
                        .deadline
                        .filter(|at| *at - ctx.now <= ANSWER_DEADLINE_WINDOW)?;
                    Some(WorkItem {
                kind: WorkKind::AnswerDeadline {
                    conversation_id: d.conversation_id,
                    item_id: Some(d.item_id),
                    deadline,
                },
                priority: 1,
                hint: "Answer the item with jeeta_inbox_reply before its deadline; after it the \
                       platform takes no answer."
                    .into(),
            })
                }),
        );
        items.extend(p.approvals.into_iter().filter(|_| comments_on).map(|a| {
            let closed = p.closed.get(&a.conversation_id).cloned();
            WorkItem {
                priority: if a
                    .deadline
                    .is_some_and(|at| at - ctx.now <= ANSWER_DEADLINE_WINDOW)
                {
                    1
                } else {
                    2
                },
                hint: if closed.is_some() {
                    CLOSED_DRAFT_HINT
                } else {
                    "Read the held reply, then approve it (an edit is fenced again) or discard it."
                }
                .into(),
                kind: WorkKind::ApproveReply {
                    outbox_id: a.outbox_id,
                    conversation_id: a.conversation_id,
                    deadline: a.deadline,
                    closed,
                },
            }
        }));
    }
    items.extend(community.into_iter().map(|w| WorkItem {
        priority: w.task.priority(),
        hint: w.task.hint().into(),
        kind: WorkKind::Community(w),
    }));
    items.extend(enable_comment_items(deps, &capabilities));
    if let Some(p) = studio {
        items.extend(
            p.slots
                .into_iter()
                // Only a slot that asks for a piece: one a person approved is left as it is.
                .filter(|s| s.needs_piece && ctx.permissions.contains(&Permission::SocialWork))
                .map(|s| WorkItem {
                    kind: WorkKind::StudioSlot {
                        slot_id: s.slot.id,
                        overdue: s.overdue,
                    },
                    priority: if s.overdue { 1 } else { 2 },
                    hint: "This slot needs its piece: it has none, a person asked for a change, or the material check holds it. Read jeeta_studio_slot_get and submit the piece with jeeta_studio_piece_submit."
                        .into(),
                }),
        );
        items.extend(
            p.post_requests
                .into_iter()
                .filter(|_| ctx.permissions.contains(&Permission::SocialWork))
                .map(|q| WorkItem {
                    kind: WorkKind::StudioPostRequest {
                        post_request_id: q.id,
                    },
                    priority: 2,
                    hint:
                        "Plan posts from the request's materials (jeeta_studio_post_requests) and \
                   answer it with jeeta_studio_posts_propose: each post's format, channel, \
                   time, materials, subject and hypothesis, within the caps."
                            .into(),
                }),
        );
        items.extend(
            p.approvals
                .into_iter()
                .filter(|target| match target {
                    crate::ports::studio::ApprovalTarget::Slot(_) => {
                        ctx.permissions.contains(&Permission::SocialManage)
                    }
                    crate::ports::studio::ApprovalTarget::BudgetMove(_) => {
                        ctx.permissions.contains(&Permission::AdsManage)
                            && ctx.permissions.contains(&Permission::AdsWork)
                    }
                })
                .map(|target| WorkItem {
                    kind: WorkKind::StudioApproval { target },
                    priority: 2,
                    hint: "An owner or manager human must grant revision-bound Studio consent."
                        .into(),
                }),
        );
        items.extend(p.budget_moves.into_iter().filter(|_| ctx.permissions.contains(&Permission::AdsWork)).map(|m| WorkItem {
            kind: WorkKind::StudioBudgetMove {
                budget_move_id: m.id,
            },
            priority: 2,
            hint: if p.blockers.iter().any(|b| {
                b.target == crate::ports::studio::ApprovalTarget::BudgetMove(m.id)
                    && b.reason == "binding_stale"
            }) {
                "Rebind the ad set to the current verified account, then create a new budget move."
                    .into()
            } else {
                "Review the queued Studio budget move and its blockers.".into()
            },
        }));
    }
    if let Some(p) = pool {
        items.extend(
            p.research_due
                .into_iter()
                .map(|(task_id, remaining_today)| WorkItem {
                    kind: WorkKind::ResearchDue {
                        task_id,
                        remaining_today,
                    },
                    priority: 3,
                    hint: "Read jeeta_prospects_playbook and the task (jeeta_research_tasks_get), \
                           claim it (jeeta_research_tasks_claim), research businesses with your \
                           own tools and record each with jeeta_prospects_create."
                        .into(),
                }),
        );
        if p.to_promote > 0 {
            items.push(WorkItem {
                kind: WorkKind::ProspectsToPromote {
                    count: p.to_promote,
                },
                priority: 3,
                hint: "Promote the qualified prospects (jeeta_prospects_list with status \
                       qualified) with jeeta_prospects_promote: each becomes an inbox person \
                       with an owner."
                    .into(),
            });
        }
        if p.to_score > 0 {
            items.push(WorkItem {
                kind: WorkKind::ProspectsToScore { count: p.to_score },
                priority: 3,
                hint: "Score the new prospects (jeeta_prospects_list with status new) with \
                       jeeta_prospects_score, sending the playbook's rubric_digest."
                    .into(),
            });
        }
    }
    if unprocessed > 0 {
        items.push(WorkItem {
            kind: WorkKind::UnprocessedMessages { count: unprocessed },
            priority: 1,
            hint: "Customer messages could not be processed: read them with jeeta_events_list \
                   (unprocessed true)."
                .into(),
        });
    }
    if let Some((ownerless, stalled)) = distribution {
        if ownerless.count > 0 {
            items.push(WorkItem {
                kind: WorkKind::OwnerlessJourneys {
                    count: ownerless.count,
                    oldest_journey_id: ownerless.oldest_journey_id,
                },
                priority: 2,
                hint: "Open journeys have no owner: assign each with \
                       jeeta_inbox_journeys_assign_owner, or hand them out with \
                       jeeta_distribution_backfill (jeeta_distribution_get shows who is eligible)."
                    .into(),
            });
        }
        if stalled > 0 {
            items.push(WorkItem {
                kind: WorkKind::AssignmentStalled { count: stalled },
                priority: 2,
                hint: "Assignments passed their SLA after the last reassignment: find them with \
                       jeeta_distribution_assignments_list and give each an owner with \
                       jeeta_inbox_journeys_assign_owner."
                    .into(),
            });
        }
    }
    if let Some(p) = outreach {
        items.extend(p.approvals.into_iter().map(|(campaign_id, revision)| {
            WorkItem {
                kind: WorkKind::CampaignApproval {
                    campaign_id,
                    revision,
                },
                priority: 2,
                hint: "Read the campaign (jeeta_outreach_campaigns_get) and its audience \
                           (jeeta_outreach_audience_preview); a person with outreach.manage \
                           approves its revision with jeeta_outreach_campaigns_approve."
                    .into(),
            }
        }));
        items.extend(p.blocked.into_iter().map(|(campaign_id, reason)| {
            WorkItem {
                kind: WorkKind::CampaignBlocked {
                    campaign_id,
                    reason,
                },
                priority: 2,
                hint: if reason == super::outreach::reach::IYS_LOOKUP_UNAVAILABLE {
                    "The campaign's business recipients wait: the İYS lookup is required and no \
                     İYS connection is set up. A person connects İYS on the workspace's SMS \
                     line; the campaign then goes on by itself."
                } else {
                    "The campaign was paused for its bounces, complaints or mailbox: read \
                     jeeta_outreach_report and the campaign, fix the cause (the audience, the \
                     mailbox), then resume or cancel it with jeeta_outreach_campaigns_control."
                }
                .into(),
            }
        }));
        items.extend(
            p.personalization_due
                .into_iter()
                .map(|(campaign_id, count)| WorkItem {
                    kind: WorkKind::PersonalizationDue { campaign_id, count },
                    priority: 2,
                    hint: "Enrollments send within a day and miss custom values their step \
                           needs: read them with jeeta_outreach_enrollments_list (status \
                           active) and write the values with jeeta_outreach_personalize."
                        .into(),
                }),
        );
        if p.promoted_not_contacted > 0 {
            items.push(WorkItem {
                kind: WorkKind::PromotedNotContacted {
                    count: p.promoted_not_contacted,
                },
                priority: 3,
                hint: "Promoted prospects were not written to: enroll them in a campaign with \
                       jeeta_outreach_enroll (person_ids), or reach them from the inbox."
                    .into(),
            });
        }
    }
    items.extend(shoots.into_iter().map(|q| {
        WorkItem {
            kind: WorkKind::StudioShootRequest {
                shoot_request_id: q.id,
            },
            priority: 3,
            hint:
                "Studio needs this material (jeeta_studio_shoot_list). You cannot shoot it: Jeeta \
               itself reminds the person who films 7 and 2 days before. When nobody is named and \
               the owner told you who films, or on which day, record it with \
               jeeta_studio_shoot_plan (one day for everything open). Or add an AI supporting \
               visual (jeeta_studio_material_add); a real photo or video is the owner's."
                    .into(),
        }
    }));
    items.extend(analyses);
    items.extend(productions);
    items.extend(projects);
    items.extend(waiting);
    items.extend(campaigns);
    items.extend(showcase_items(deps, ctx).await?);
    // Declaring, verifying and connecting a capability need `capabilities.manage`: as with
    // every item, one is listed only to a caller who can clear it, or an agent's check-in would
    // never come back empty.
    if ctx.permissions.contains(&Permission::CapabilitiesManage) {
        items.extend(capability_items(&capabilities));
    } else {
        items.extend(capability_items(&capabilities).into_iter().filter(|i| {
            !matches!(
                i.kind,
                WorkKind::DeclareFirstCapability
                    | WorkKind::VerifyCapability { .. }
                    | WorkKind::ConnectConnector { .. }
                    | WorkKind::ReconnectConnector { .. }
            )
        }));
    }
    items.extend(inbound_items(inbound));
    items.extend(flow_items);
    items.retain(|item| {
        let modules = work_modules(&item.kind, &installed);
        actionable(&item.kind)
            && (modules.is_empty() || modules.iter().any(|m| offered[m]))
            && super::seats::has_a_module(item, &installed)
    });
    if !seats.is_empty() {
        items.retain(|item| super::seats::keeps(&seats, item, &installed));
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        let who = super::copies::Reading::Seated(&seats);
        super::copies::narrow(deps, repos.as_mut(), who, &mut items, ctx.now).await?;
    }
    let agent_reads = ctx.agent_connection_id.is_some();
    items.sort_by_key(|item| {
        // Last of its priority: a review, whose hour is its own, and what an agent cannot film.
        let last = match item.kind {
            WorkKind::ReviewDue(_) => item.priority == 2,
            WorkKind::StudioShootRequest { .. } => agent_reads,
            _ => false,
        };
        (item.priority, last)
    });
    Ok(PendingOut {
        rule: ctx.agent_connection_id.is_some().then_some(RULE),
        knowledge,
        strategy: state,
        items,
        agent,
    })
}

/// An agent's check-in: what is pending ([`pending`]), with the caller seen at `ctx.now`, so
/// its `agent.overdue` is `false` (the latest sighting is now). Only an agent may check in, else
/// `FORBIDDEN` with `details.reason = "agents_only"`; it needs `workspace.read`.
///
/// Writes `work.checkin` about the agent's connection (payload `{}`) unless that connection's
/// last check-in was ledgered less than [`CHECKIN_LEDGER_RESOLUTION`] before `ctx.now`. Keeps
/// the check-in for learning the agent's interval (`wake::checkin_began`), and, once what is
/// pending was read, drops the agent's pending wake unless a person asked for something after
/// the check-in began (`wake::checkin_seen`). The
/// connection's `last_seen_at` is not touched here: the MCP gate moves it on every call. Two
/// check-ins racing on one connection may both be ledgered.
///
/// The bundle that looks up and writes the check-in ends (committed, or dropped when nothing is
/// written) before what is pending is read, which opens bundles of its own: holding it meanwhile
/// would take two pool connections per check-in, and a burst of check-ins could hold every
/// connection while each waits for another.
pub async fn checkin(deps: &Deps, ctx: &Ctx) -> Result<PendingOut, AppError> {
    let Actor::Agent { connection_id, .. } = ctx.actor else {
        return Err(AppError {
            code: ErrorCode::Forbidden,
            message: "only an agent checks in".into(),
            details: json!({ "reason": "agents_only" }),
        });
    };
    ctx.require(Permission::WorkspaceRead)?;
    let seen = {
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        let key = repos
            .agent_connections()
            .find(connection_id)
            .await?
            .map(|c| c.api_key_id);
        let pending = match key {
            Some(key) => wake::checkin_began(repos.as_mut(), key, ctx.now)
                .await?
                .map(|seq| (key, seq)),
            None => None,
        };
        if !checked_in_lately(repos.as_mut(), connection_id, ctx.now).await? {
            let in_force = version_in_force(repos.as_mut()).await?;
            let mut entry =
                ledger_entry(ctx, CHECKIN, "agent_connection", connection_id, json!({}))?;
            entry.strategy_version_id = in_force.map(|id| id.as_uuid());
            repos.ledger().append(entry).await?;
        }
        repos.commit().await?;
        pending
    };
    let out = pending_as_seen(deps, ctx, Some(ctx.now), None).await?;
    // The agent has read its work: a wake asked for before the check-in began is not needed.
    if let Some((key, seq)) = seen {
        wake::checkin_seen(deps, ctx.workspace_id, key, seq).await?;
    }
    Ok(out)
}

/// Sets how often the workspace's agent is expected to check in, and returns the check-in state
/// under the new interval. Needs `team.manage`; `minutes` must be
/// [`MIN_AGENT_CHECKIN_INTERVAL_MINUTES`] (a quarter hour) to
/// [`MAX_AGENT_CHECKIN_INTERVAL_MINUTES`] (a week), else `VALIDATION` naming `minutes`.
///
/// Writes `work.set_checkin_interval` about the workspace's policy (payload `minutes`).
pub async fn set_checkin_interval(
    deps: &Deps,
    ctx: &Ctx,
    minutes: u32,
) -> Result<AgentState, AppError> {
    ctx.require(Permission::TeamManage)?;
    if !(MIN_AGENT_CHECKIN_INTERVAL_MINUTES..=MAX_AGENT_CHECKIN_INTERVAL_MINUTES).contains(&minutes)
    {
        return Err(invalid(
            "minutes",
            &format!(
                "minutes must be {MIN_AGENT_CHECKIN_INTERVAL_MINUTES} to \
                 {MAX_AGENT_CHECKIN_INTERVAL_MINUTES}"
            ),
        ));
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let mut policy: WorkspacePolicy = repos.workspace_policy().get().await?;
    policy.agent_checkin_interval_minutes = minutes;
    repos.workspace_policy().set(policy, ctx.now).await?;
    let in_force = version_in_force(repos.as_mut()).await?;
    let mut entry = ledger_entry(
        ctx,
        "work.set_checkin_interval",
        "workspace_policy",
        ctx.workspace_id,
        json!({ "minutes": minutes }),
    )?;
    entry.strategy_version_id = in_force.map(|id| id.as_uuid());
    repos.ledger().append(entry).await?;
    let state = agent_state(repos.as_mut(), ctx.now, None).await?;
    repos.commit().await?;
    Ok(state)
}

// ---------------------------------------------------------------------------------------------
// Rules
// ---------------------------------------------------------------------------------------------

/// At most this many open notes are listed in one check-in, newest first.
const NOTES_LISTED: u32 = 50;

/// The knowledge base's items (design 2026-11-19 §5.2), each listed only to a caller who can
/// clear it (the `consult_strategy` item the strategy listed to every caller is not repeated):
///
/// - `knowledge_empty`: a person in person holding `team.manage`, while no live card has text; and
///   an agent with any work permission until something was proposed;
/// - `knowledge_derive`: an agent holding the part's work permission (`content.work` for
///   posting, `prospects.work` for prospecting), while a frame exists and the part is due;
/// - `knowledge_note`: an agent with any work permission, for each open note no other
///   connection holds a live claim on (its own claim is listed again, to be filed);
/// - `knowledge_proposal`: a person in person holding `team.manage`, for each pending proposal.
async fn knowledge_items(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    state: &KnowledgeState,
) -> Result<Vec<WorkItem>, AppError> {
    let mut items = Vec::new();
    let connection = ctx.agent_connection_id;
    let person = connection.is_none() && matches!(ctx.actor, Actor::Human { .. });
    let manages = ctx.permissions.contains(&Permission::TeamManage);
    if person && manages && state.empty {
        items.push(WorkItem {
            kind: WorkKind::KnowledgeEmpty,
            priority: 1,
            hint: KNOWLEDGE_EMPTY_HINT.into(),
        });
    }
    // An agent cannot write a card, but it can find out what belongs on them and propose it: once,
    // so an owner who turned its words down is not asked again.
    if connection.is_some()
        && state.empty
        && super::knowledge::WORK_PERMISSIONS
            .iter()
            .any(|p| ctx.permissions.contains(p))
        && repos.knowledge().proposals(None).await?.is_empty()
    {
        items.push(WorkItem {
            kind: WorkKind::KnowledgeEmpty,
            priority: 1,
            hint: KNOWLEDGE_EMPTY_AGENT_HINT.into(),
        });
    }
    if connection.is_some() && state.frame.is_some() {
        for part in &state.derive_due {
            let (permission, hint) = match part {
                DerivePart::Posting => (Permission::ContentWork, DERIVE_POSTING_HINT),
                DerivePart::Prospecting => (Permission::ProspectsWork, DERIVE_PROSPECTING_HINT),
            };
            if ctx.permissions.contains(&permission) {
                items.push(WorkItem {
                    kind: WorkKind::KnowledgeDerive {
                        kb_revision: state.revision,
                        part: *part,
                    },
                    priority: 2,
                    hint: hint.into(),
                });
            }
        }
    }
    if let Some(connection) = connection
        && super::knowledge::WORK_PERMISSIONS
            .iter()
            .any(|p| ctx.permissions.contains(p))
    {
        let notes = repos
            .knowledge()
            .notes(Some(jt_knowledge::NoteStatus::Open), NOTES_LISTED)
            .await?;
        for note in notes {
            let free = note
                .live_claim(ctx.now)
                .is_none_or(|c| c.connection_id == connection);
            if free {
                items.push(WorkItem {
                    kind: WorkKind::KnowledgeNote {
                        note_id: note.id,
                        expected_revision: note.revision,
                    },
                    priority: 2,
                    hint: KNOWLEDGE_NOTE_HINT.into(),
                });
            }
        }
    }
    if person && manages {
        let pending = repos
            .knowledge()
            .proposals(Some(jt_knowledge::ProposalStatus::Pending))
            .await?;
        items.extend(pending.into_iter().map(|p| {
            WorkItem {
                kind: WorkKind::KnowledgeProposal { proposal_id: p.id },
                priority: 3,
                hint:
                    "An agent proposed a change to the knowledge base; the owner adds or skips it \
                   in Knowledge base."
                        .into(),
            }
        }));
    }
    Ok(items)
}

/// The person's item while the knowledge base is empty.
const KNOWLEDGE_EMPTY_HINT: &str = "The knowledge base is empty: every module works, but \
    nothing says who the business is, what it sells and how it speaks, so what is planned and \
    written is generic and no automatic reply is sent until the owner writes at least one card \
    in Knowledge base (or adds a proposal waiting there).";

/// The agent's item while the knowledge base is empty.
const KNOWLEDGE_EMPTY_AGENT_HINT: &str = "This is yours to do before anything else: the owner has \
    not written who the business is, so whatever you plan would be generic. Find it out as an \
    agency does before its first post: read the posts of the connected accounts \
    (jeeta_social_accounts_list, jeeta_social_own_posts), look at the library \
    (jeeta_studio_materials_list) and at the business's own website where a post or the account \
    names it. Then propose the cards with jeeta_strategy_proposal_create (kind card_new), in the \
    owner's language and plain words, one each: who the business is, what it sells (a price only \
    as the business itself states it), who buys, and what must never be said or shown where the \
    business's own words say so. Propose only what you read there and name where in reason; where \
    there is nothing to read, propose nothing and tell the owner in one line that the cards in \
    Knowledge base wait for them. The owner adds each with one tap; nothing counts before that.";

/// What the posting agent does when a card the posting part is derived from changed.
const DERIVE_POSTING_HINT: &str = "The owner changed a card the posting work is derived from. \
    Read jeeta_strategy_knowledge_get and derive from the cards (who_we_are, products_prices, \
    customers, post_ideas, past_conversations and the owner's own cards) the audience \
    (segments), the topics (what posts are about) and, when it changed, the objective. Send only \
    what changed: a topic or segment that stays is sent exactly as frame.topics and \
    frame.audience have it (same id, key, title, angle, metric); a reworded card is no reason to \
    reword a topic; a topic whose meaning changed is a new topic (no id). At most 30 topics. A \
    topic you leave out gets no new post, waits under frame.closing while it has planned posts \
    (has_posts), and is retired after them: posts a person already approved stay as they are and \
    go out as planned, so never resubmit or replace them. Apply with \
    jeeta_strategy_frame_apply, parts [posting] and the kb_revision you read; when nothing \
    changed send parts [posting] alone: it answers applied false and clears this item. \
    Identity, channels, prohibitions, goals and budgets are not yours: the system takes them \
    from the cards and the owner's rules.";

/// What the research agent does when a card the prospecting part is derived from changed.
const DERIVE_PROSPECTING_HINT: &str = "The owner changed whom the business looks for (cards \
    who_we_seek, customers or the owner's own cards). Read jeeta_strategy_knowledge_get \
    (frame.prospecting is the ICP and rubric in force, frame.audience the segment keys) and \
    jeeta_prospects_playbook, and derive the ICP entries and the rubric. Send an entry that \
    stays exactly as frame.prospecting.icp has it (same key, same text: its standing research \
    task and today's count carry over); a new or changed entry gets a new key. Every \
    entry and criterion has a name the owner reads, in English with all its \
    letters: name those that have none (a name changes no task and no score). segment_key is a \
    key of frame.audience; for a kind of business no segment covers, add the segment in \
    prospecting.segments (key, name, description). Change the rubric only when a card asks for \
    it: scores of the old rubric become stale (rubric_mismatch). Apply with \
    jeeta_strategy_frame_apply, parts [prospecting] and the kb_revision you read; nothing \
    changed: parts [prospecting] alone.";

/// What an agent does with a note the owner wrote.
const KNOWLEDGE_NOTE_HINT: &str = "The owner told the agents something. Claim the note with \
    jeeta_strategy_note_claim (note_id, expected_revision), read its text, links and files, and \
    close it with jeeta_strategy_note_file with what it asks, as the owner's own words: cards \
    (knowledge: send that card's whole new body keeping everything the owner wrote, or a new \
    card when none fits), rules (a prohibition the owner states), goals (a goal the owner \
    states), post_request ({}: the owner asks for a post; it opens a content as if the owner \
    wrote the note in Studio, the note's images and videos its files), and \
    proposals (ids of proposals you made with jeeta_strategy_proposal_create for what you \
    inferred and the owner did not say). summary is one line in English the owner reads. \
    Dismiss only a note with nothing to act on, with a reason in English that says \
    where the answer is. The ad budget, the message limit and the approval switch are the \
    owner's alone: a note asking to change them is dismissed with a reason that sends the owner \
    to Kurallar. A note does not let you replace a post a person already approved: when it \
    asks to change one, dismiss it with a reason saying the owner asks for the change on that \
    post in Studio (Ask for a change). After filing, call jeeta_work_pending again and do the knowledge_derive it lists.";

/// The item of capability `c`, of a kind verified by its heartbeat, while it reads `declared`,
/// `stale` or `unreachable` (its bridge does not report it): each such kind has its own, cleared
/// by its own bridge's registration. `None` for any other kind.
pub fn offline_item(c: &Capability) -> Option<WorkItem> {
    let (name, last_seen_at) = (c.name.clone(), c.last_verified_at);
    let (kind, hint) = match c.kind_key.as_str() {
        VOICE_BRIDGE_KIND => (
            WorkKind::VoiceBridgeOffline {
                capability_id: c.id,
                name,
                last_seen_at,
            },
            "The voice bridge has not registered in the last minute (or never has), so agent \
             calls through it are refused: ask the operator to check the jeeta-voice-bridge \
             service on the server (docs/operations/voice-bridge.md). It cannot be verified by \
             evidence.",
        ),
        PHONE_KIND => (
            WorkKind::PhoneOffline {
                capability_id: c.id,
                name,
                last_seen_at,
            },
            "No device bridge has listed this phone in the last minute (or ever), so commands for \
             it are refused (device_offline): ask the owner to check that it is plugged into the \
             PC, unlocked, with USB debugging allowed, and that the jeeta-device-bridge program \
             runs there. It cannot be verified by evidence; retire it with \
             jeeta_capability_retire if it is no longer used.",
        ),
        _ => return None,
    };
    Some(WorkItem {
        kind,
        priority: 2,
        hint: hint.to_owned(),
    })
}

/// The capabilities' items, in their order: each agent or device capability to verify, each
/// connector to connect, each capability verified by its heartbeat that does not report (a voice
/// bridge, a phone: [`offline_item`]); and, when none is live, declaring the first.
fn capability_items(capabilities: &[CapabilityOut]) -> Vec<WorkItem> {
    let mut items = Vec::new();
    for out in capabilities {
        let c = &out.capability;
        let status = out.effective_status;
        if c.kind().is_some_and(|k| k.heartbeat().is_some()) {
            if matches!(
                status,
                EffectiveStatus::Declared | EffectiveStatus::Stale | EffectiveStatus::Unreachable
            ) {
                items.extend(offline_item(c));
            }
            continue;
        }
        match c.reach {
            Reach::Agent | Reach::Device
                if matches!(status, EffectiveStatus::Declared | EffectiveStatus::Stale) =>
            {
                let stale = status == EffectiveStatus::Stale;
                let hint = if stale {
                    "Its verification is older than its policy allows: check it again and \
                     verify it with jeeta_capability_verify, giving evidence of what you ran or \
                     saw."
                } else {
                    "Declared but not verified: check it and verify it with \
                     jeeta_capability_verify, giving evidence of what you ran or saw."
                };
                items.push(WorkItem {
                    kind: WorkKind::VerifyCapability {
                        capability_id: c.id,
                        name: c.name.clone(),
                        stale,
                    },
                    priority: 2,
                    hint: hint.to_owned(),
                });
            }
            Reach::Connector
                if status == EffectiveStatus::Unreachable && connector::reconnect_required(c) =>
            {
                items.push(WorkItem {
                    kind: WorkKind::ReconnectConnector {
                        capability_id: c.id,
                        name: c.name.clone(),
                    },
                    priority: 1,
                    hint: "Its provider no longer accepts its login: ask the owner to reconnect \
                           it (jeeta_connector_reconnect gives the sign-in link to hand them; a \
                           NetGSM line takes new credentials with \
                           jeeta_connector_set_credentials)."
                        .to_owned(),
                });
            }
            Reach::Connector if status == EffectiveStatus::Declared => items.push(WorkItem {
                kind: WorkKind::ConnectConnector {
                    capability_id: c.id,
                    name: c.name.clone(),
                },
                priority: 2,
                hint: "Declared but not connected: its account must be connected so that its \
                       connector can reach and verify it."
                    .to_owned(),
            }),
            Reach::Agent | Reach::Device | Reach::Connector => {}
        }
    }
    let any_live = capabilities
        .iter()
        .any(|c| c.effective_status != EffectiveStatus::Retired);
    if !any_live {
        items.push(WorkItem {
            kind: WorkKind::DeclareFirstCapability,
            priority: 3,
            hint: "No capability is declared: declare what the workspace can act through (its \
                   accounts, devices and your own access) with jeeta_capability_declare."
                .to_owned(),
        });
    }
    items
}

/// The inbound events' item, when `count` (capped) are unprocessed.
fn inbound_items(count: u32) -> Option<WorkItem> {
    (count > 0).then(|| WorkItem {
        kind: WorkKind::InboundEvents { count },
        priority: 2,
        hint: "Inbound events (messages, delivery statuses, leads, calls, consent changes) await \
               handling: read them with jeeta_events_pending, oldest first, and acknowledge each \
               one you have handled with jeeta_events_ack."
            .to_owned(),
    })
}

/// The workspace's check-in state at `now`: the latest sight of any of its connections, and of
/// `seen_now` (a caller seen at the time of its call, if any), under its interval.
async fn agent_state(
    repos: &mut dyn TenantRepos,
    now: OffsetDateTime,
    seen_now: Option<OffsetDateTime>,
) -> Result<AgentState, AppError> {
    let fallback = repos
        .workspace_policy()
        .read()
        .await?
        .agent_checkin_interval_minutes;
    let intervals = wake::intervals(repos, fallback).await?;
    let connections = repos.agent_connections().list().await?;
    let last_seen_at = connections
        .iter()
        .map(|c| c.last_seen_at)
        .chain(seen_now)
        .max();
    // The interval of the agent seen last (learned from its own check-ins, else the
    // workspace's number): the one whose lateness the workspace's state tells.
    let interval_minutes = connections
        .iter()
        .max_by_key(|c| c.last_seen_at)
        .and_then(|c| intervals.get(&c.api_key_id).copied())
        .unwrap_or(fallback);
    Ok(AgentState {
        last_seen_at,
        interval_minutes,
        overdue: agents::overdue(last_seen_at, interval_minutes, now),
    })
}

/// Whether connection `connection_id` has a check-in ledgered less than
/// [`CHECKIN_LEDGER_RESOLUTION`] before `now`.
async fn checked_in_lately(
    repos: &mut dyn TenantRepos,
    connection_id: AgentConnectionId,
    now: OffsetDateTime,
) -> Result<bool, AppError> {
    let last = repos.ledger().last_checkin_at(connection_id).await?;
    Ok(last.is_some_and(|at| now - at < CHECKIN_LEDGER_RESOLUTION))
}

/// The id of the approved version in force, if any.
async fn version_in_force(
    repos: &mut dyn TenantRepos,
) -> Result<Option<StrategyVersionId>, AppError> {
    Ok(repos.strategy().current_approved().await?.map(|v| v.id))
}

/// The Meta surface capabilities (Facebook Pages, Instagram accounts) not retired whose platform
/// comment flag is on for their login but whose grant lacks the comment permissions
/// ([`super::inbox::public::CommentStatus::Reconnect`]): an `EnableComments` item each. With the
/// flags off, none.
fn enable_comment_items(deps: &Deps, capabilities: &[CapabilityOut]) -> Vec<WorkItem> {
    capabilities
        .iter()
        .map(|out| &out.capability)
        .filter(|c| {
            matches!(c.kind_key.as_str(), "facebook_page" | "instagram")
                && c.status != jt_capability::StoredStatus::Retired
        })
        .filter(|c| {
            super::inbox::public::comment_status(deps.apps.as_ref(), c)
                == Some(super::inbox::public::CommentStatus::Reconnect)
        })
        .map(|c| WorkItem {
            kind: WorkKind::EnableComments {
                capability_id: c.id,
                name: c.name.clone(),
            },
            priority: 3,
            hint: "Comments are on for this platform, but this account's grant lacks the comment \
                   permissions: ask a human to reconnect it (jeeta_connector_reconnect)."
                .into(),
        })
        .collect()
}

/// What an agent that has never seen the system needs to carry a production area to its package:
/// what to read, what to call, in which order (design 2026-11-10 S26, 2026-11-19 §5.2).
const CONTENT_AREA_HINT: &str = "Carry this production area to a content package; nobody approves \
    it in between. (1) Read jeeta_strategy_knowledge_get (cards, rules, goals, open notes) and \
    jeeta_studio_project_get: `brief` is the goal in the owner's words when a person asked for \
    it; `hints` holds a platform or format a person chose (empty: you choose, among every \
    connected account; when the brief names a platform, such as 'TikTok only', make versions \
    only for it and set their capability_id); `redo_note` on this item, when present, says what \
    the person wants changed. Never cross the rules: the prohibitions are the owner's and bind \
    every word you write. (2) Take the area with jeeta_content_area_claim at expected_revision \
    and keep the claim_token; the claim lasts 30 minutes from your last report, and the area \
    leaves your check-in while you hold it. (3) Follow the 14 steps of the content module's \
    workflow (jeeta_modules_list) and report where you are with jeeta_content_area_progress. (4) \
    Use the area's materials, or make a visual with your own tools. A product or character that \
    jeeta_studio_materials_list names with state reference is always made from that picture (jeeta_studio_material_preview, \
    given to your tool as the image to start from), so it looks the same in every post; compare \
    the two before you deliver. When one the business shows again and again has no reference, \
    name its best clean photo with jeeta_studio_material_tag (reference). Upload the visual with \
    jeeta_studio_file_upload, add it with jeeta_studio_material_add (genel true, origin \
    ai_generated with the name of the tool that made it, depicts [] and \
    share shareable; a visual showing a person, a name or a logo takes a person's permission \
    instead) and attach it with jeeta_studio_project_materials. A material you add may appear \
    in your check-in as a studio_material_analysis item. A visual you made cannot be delivered \
    before that look: claim it with jeeta_studio_material_analysis_claim, open the finished file \
    as a stranger scrolling past would, and complete it with its quality; when it is not \
    publishable, make a better one or use a real photo, and never deliver a poor one to fill \
    the day. A visual you made may be a version's only material when the version speaks about nothing \
    specific: beside it, name no recorded event (jeeta_studio_olays_list), nor its place, date \
    or client. When the work needs a real photo or video, ask with \
    jeeta_studio_project_request and give the area back with jeeta_content_area_release; it \
    returns to your check-in once the capture is there. (4b) Studio. Read \
    jeeta_content_studio_get (`studio` on this item says what it expects next). Report kind and \
    aspects at step 3 unless the person chose them. For video: write the edit with \
    jeeta_content_edit_plan (stable ids, integer milliseconds), record each piece of work with \
    jeeta_content_run_record (model and declared cost), render each format yourself and register \
    it with jeeta_content_render_add, and deliver only fresh renders. A video is finished, and \
    accepted, only when: something is seen or read in its first 3 seconds that says why to stay \
    (an overlay or a caption there, the idea's hook); every spoken word is captioned; it has a \
    cover (the edit's cover or a cover render) that reads when cut to 3:4 in the profile's grid; \
    its music carries a licence (music.rights) or there is none; and no source bears another \
    platform's watermark. When nobody speaks in the footage, let a narration (voice) or \
    overlays tell it. Keep words out of the top 14 % and bottom 35 % of a 9:16 frame and out of its \
    outer 6 %, where the platform's own buttons sit. No moving footage: a reel can be made of \
    good real photos, each held 2 to 3 seconds with a slow move. Never change what the \
    person locked: propose. Answer standing requests from their node on. In guided mode the \
    server ends your claim after each step: give the area back and wait. Use the effective \
    model of each job kind; see docs/operations/studio.md. (5) Deliver every platform version in \
    one call to jeeta_content_area_deliver. hypothesis_id: when a person asked for this area \
    (requested_by), leave it out (the post is the owner's request); otherwise name the topic of \
    jeeta_strategy_knowledge_get frame.topics the version is about; never name the owner's \
    request. With no connected account leave capability_id out. A refusal lists, by version \
    index, what to fix: fix it and deliver again with a new request_key. Three refusals in a row \
    hand the area to a person. An accepted delivery finishes the area; when a person asked for \
    it, the social agent is woken for its time. Only \
    this area is yours to redo: a post a person already approved stays as it is unless a person \
    asked for a change.";

/// What the agent analysing a material a person dropped with no olay does (design 2026-11-18 §3).
const UNFILED_ANALYSIS_HINT: &str = "A person uploaded this material with no olay: analyse it and \
    file it. Claim it with jeeta_studio_material_analysis_claim at expected_revision and inspect \
    the short-lived preview with your own tools; read jeeta_studio_olays_list for the olays it may \
    belong to (their kinds and dates) and jeeta_studio_material_intelligence_list to reuse groups \
    and labels. Look for every face, name, child, client logo and corporate reference and mark \
    each in depicts, then send sensitive_checked true: the owner's own photo becomes shareable by \
    itself only when you checked and found none. Send quality, your verdict on what you see: \
    publishable only for a sharp, natural file the owner would be proud to show, else needs_crop \
    or unusable. For a video also send its transcript (who speaks when, in milliseconds, in \
    their own words; no segment when nobody speaks), its length_ms, and the watermark of any \
    app or platform burned into it: search, captions and the shorts cut from it live on these. \
    Name it so a person finds it a year later: title says what is seen in three to six words of \
    English, never a camera's file name, and group_name is the same for everything \
    of one shoot, product or customer (reuse a name you find). \
    Complete with \
    jeeta_studio_material_analysis_complete and a filing: olay_id of the \
    existing olay it comes from, or new_olay (kind, title, starts_on, ends_on, and place, occasion \
    or notes when known) when none fits, or genel only for an AI image. Never infer event dates \
    from upload time; when you cannot tell where it belongs, complete without a filing and a \
    person files it. Never infer its share permission. A person's upload may wake you; otherwise \
    poll jeeta_work_checkin.";

/// What an agent that has never seen the system needs to plan an ad campaign.
const ADS_PLAN_HINT: &str = "An ad campaign waits for its plan. Read it with \
    jeeta_ads_campaign_get (its goal, its total budget in minor units, its start), then claim it \
    with jeeta_ads_campaign_claim (campaign_id, expected_revision); the answer carries a \
    claim_token. Read jeeta_strategy_knowledge_get: the ad budget of its rules is the hard limit \
    every campaign is held against, and frame.topics are the ids each ad names as hypothesis_id; \
    a topic you run ads for needs a paid cadence: set it with jeeta_strategy_frame_apply \
    paid_cadence (it retires nothing). Read the ad accounts (jeeta_capability_list, group ads). The ad account you choose decides the platform \
    (the campaign's own account when a person chose one), and the platform decides what a plan \
    carries: `platforms` in the campaign_get answer says it field by field. On Meta (meta_ads): \
    the Facebook Page (kind facebook_page), one shareable image of the library per ad \
    (jeeta_studio_materials_list), a primary text, a headline, a call to action; the result is \
    link_click to a website or lead_form; an audience and placements. On Google (google_ads): \
    search ads, each 3 to 15 headlines and 2 to 4 descriptions, the plan's keywords (the \
    searches the ads answer), the countries and a website; no image, no page, no age range, \
    and at least 72 hours of run. On LinkedIn (linkedin_ads): one shareable JPG, PNG or GIF \
    image per ad, a primary text, a headline, a call to action LinkedIn has a button for, the \
    countries and a website; no page (the ad speaks as the company page of the ad account), no \
    description, no age range or gender (LinkedIn's targeting may not be used to discriminate \
    by them). On TikTok (tiktok_ads): one shareable JPG or PNG image per ad, one primary text \
    of at most 100 characters without emoji, a call to action, the countries and a website; \
    no headline, no description, no page (the ad speaks as the TikTok account linked to the ad \
    account, and Jeeta adds the music a TikTok image ad needs), no age range. On X (x_ads): \
    one shareable JPG or PNG image per ad, a primary text of at most 280 characters (the post) \
    and a headline of at most 70 (the title of the website card under it), the countries and a \
    website; no link written out in the primary text (the card carries the address), no call \
    to action (a website card has no button), no description, no page (the ad \
    is a promoted-only post of the ads account's own X user), no age range. X does not promise \
    to stop at a campaign's total budget (hard_budget_cap is false in `platforms`): Jeeta reads \
    a running X campaign every fifteen minutes and pauses it itself once the budget is reached, \
    so a little more than the budget can be spent there. Choose an end time 24 hours to 90 \
    days after the start and \
    one to six ads, and deliver them with jeeta_ads_plan_submit (campaign_id, claim_token, \
    request_key, plan). You only decide: Jeeta checks the plan, holds the campaign's whole \
    budget against every limit and builds the campaign at the ad platform itself, paused first. \
    Name a stop_rule (what a result may cost and still pay) and a stage; keep the business's \
    customers out with a customer list no older than 90 days, and unwanted places out of the \
    account before the start (jeeta_ads_placement_controls_set); test one difference at a time. \
    A refusal names each field to fix; the third in a row hands the campaign to a person. If \
    rejected is set, the platform turned an ad down: read why in the campaign and replace that \
    ad with jeeta_ads_campaign_move (kind fix_ad).";

/// What the agent needs for its daily look at a running campaign.
const ADS_REVIEW_HINT: &str = "A running ad campaign has had no look today. Read it with \
    jeeta_ads_campaign_get: each ad's state, the daily numbers per ad (spend, impressions, \
    clicks, results; a number the platform does not give is null), the earlier moves and signs, \
    which name what is wrong with it now: an old or tired ad gets a new one in its place (add_ad \
    from the library, then pause_ad), and what only a person can change goes to the owner. Then \
    make one move with jeeta_ads_campaign_move, with its reason: pause_ad, resume_ad, add_ad, \
    fix_ad, or none when nothing should change. The budget and the end date are a person's.";

/// What the agent needs to put money behind a post that did well.
const ADS_BOOST_HINT: &str = "A post of the business did much better than its others (against_own: \
    percent of the account's middle post) and no campaign promotes it. Read it \
    (jeeta_social_own_post) and ask whether more of the right people seeing it would bring orders. \
    If so, propose one small campaign (jeeta_ads_campaign_propose) with boosts set to post_id: say \
    in reason what the post did, who should see it and why this budget. It spends nothing until a \
    person approves it. If the post's day has passed, or it shows something no longer sold, leave \
    it: it is offered for two weeks and then no more.";

/// The most reviews offered at a time: the rest come once these are written.
const MAX_REVIEWS_DUE: usize = 2;

/// How long after a review was written the next repeated check waits among the other work.
const REVIEW_REST: time::Duration = time::Duration::hours(3);

/// What an agent needs to write a review.
const REVIEW_HINT: &str = "This is yours to do even when your own instructions list other steps: \
    write this review of the business's work, as an agency does for its client. Call \
    jeeta_results_review_open (review): it answers the numbers of its days, read by the system, \
    what to look at and the form of each section. Look at everything it names before you write. \
    Then call jeeta_results_review_write (review, words) in English, in plain words \
    a busy person reads in two minutes: every number from what you were given, a reason only \
    where you can point at it, and what you do not know said as such. When \
    you could not reach a part of it, write the review from the rest and say what you could not \
    see: do not leave it unwritten for that. A refusal names the field.";

/// The most hooks offered for scoring at a time.
const MAX_HOOKS_TO_SCORE: usize = 5;

/// What an agent needs to do one piece of what the ideas are planned from.
fn board_hint(job: &super::board::BoardJob) -> String {
    use super::board::BoardJob;
    let what = match job {
        BoardJob::Trend(_) => {
            "Decide on the trend `record_id` before `until`: read it with jeeta_ideas_board \
                (kind trend) and write its decision, do or skip, and because. A do becomes an \
                idea at once with jeeta_ideas_propose; then write its idea_id."
        }
        BoardJob::CampaignIdeas(_) => {
            "The campaign `record_id` has no idea for the parts in `missing`. Read it with \
                jeeta_ideas_board (kind campaign) and write an idea for each part with \
                jeeta_ideas_propose, its campaign_id and a day in that part: a campaign is told \
                before, during and after its days."
        }
        BoardJob::CampaignResult { .. } => {
            "The campaign `record_id` is over. Read its goal and its progress with \
                jeeta_ideas_board (kind campaign) and write result: what it brought against its \
                goal, in numbers."
        }
        BoardJob::Collaboration(_) => {
            "The collaboration `record_id` goes on with `step`, until its day when there is \
                one. Read it with jeeta_ideas_board (kind partner), whose form says what each \
                field holds, and write the field of that step. Never write to a creator or a \
                brand yourself: a person sends the offer, the agreement and the product."
        }
        BoardJob::TeamPost => {
            "A campaign is on and the people of the business have nothing of it to share. \
                Write one record of kind team_post: what they may say in their own accounts \
                above the post that went out. jeeta_ideas_board with that kind gives its form."
        }
        BoardJob::ChannelPosts(c) if c.by_hand => {
            "`channel` lacks `missing` posts in the next two weeks and a person puts them out \
                there. Write each whole as a record of kind hand_post, with its day; \
                jeeta_ideas_board with that kind gives its form. Its text is its own, never a \
                copy of another channel's."
        }
        BoardJob::ChannelPosts(_) => {
            "`channel` lacks `missing` posts in the next two weeks. Plan a version for that \
                account as for any post, with a text of its own and never a copy of another \
                channel's."
        }
        BoardJob::Writing => {
            "There are no writing rules yet. Write one record of kind writing: words said and \
                never said, sen or siz, emoji, the usual call, five to ten patterns of a first \
                line, a second language when customers use one. Take them from the cards and \
                from the texts that did well (jeeta_social_own_posts). jeeta_ideas_board with \
                that kind gives its form."
        }
        BoardJob::Rival { .. } => {
            "Find one competitor and write it as a record of kind rival: a real business \
                customers also look at, some of them of the same size. Read jeeta_ideas_board \
                with that kind first: its form, those there are and those the owner turned down. \
                Look at its accounts with your own tools. `missing` more are wanted: when you \
                have time, write the next one too. The owner sees the list."
        }
        BoardJob::Campaign => {
            "No campaign began lately or is coming. Plan one as a record of kind campaign for \
                a real occasion: a season, a day the audience waits for, a new product, an \
                event, a prize draw. One goal, one message, its days and its measure. A \
                discount, a code or a budget waits for the owner's yes, so plan one that works \
                without, unless a card allows it. jeeta_ideas_board with that kind gives its \
                form."
        }
        BoardJob::Profile { .. } => {
            "Nobody looked at the profile of the account `capability_id`. Read it \
                (jeeta_social_account_get, and the page itself with your own tools) and write a \
                record of kind profile: what each part says now and what it should say. \
                jeeta_ideas_board with that kind gives its form. When you cannot see a part, \
                leave it out."
        }
        BoardJob::Series { .. } => {
            "Choose one recurring format and write it as a record of kind series: one the \
                business can film every time, from what it does anyway. Read jeeta_ideas_board \
                with that kind first: its form and those there are. `missing` more are wanted. \
                Ideas made for it later name it as series_id."
        }
        BoardJob::Channels => {
            "Nobody said yet where the business posts. For each place customers could look \
                for it, write a record of kind channel: whether it posts there, why and how \
                often. Few and kept well beats many. jeeta_ideas_board with that kind gives its \
                form."
        }
        BoardJob::ChannelLook { .. } => {
            "Nobody looked at the channel `record_id` for three months. Read what it brought \
                (jeeta_results_compare) and write its numbers, looked_on, advice and advice_why: \
                a channel that brings nothing is closed."
        }
        BoardJob::Creator { .. } => {
            "Find one content creator whose audience is this business's and write them as a \
                record of kind partner, type creator: a real account, its followers, the views \
                and likes of its last posts, whether the followers look real, and an offer \
                written for that one. Read jeeta_ideas_board with that kind first: its form and \
                those there are. `missing` more are wanted this month. They wait for the owner; \
                never write to them yourself."
        }
        BoardJob::Brand => {
            "Find one business to do something together with and write it as a record of kind \
                partner, type brand: who it is, what both sides win and an offer written for it. \
                jeeta_ideas_board with that kind gives its form. It waits for the owner; never \
                write to them yourself."
        }
    };
    format!("{BOARD_HINT}{what}{BOARD_END_HINT}")
}
const BOARD_HINT: &str = "This is yours to do in this run, even when your own instructions list \
    other steps: you keep ready what the ideas are planned from, nobody else does. ";
const BOARD_END_HINT: &str = " Read jeeta_strategy_knowledge_get before you write, and write with \
    jeeta_ideas_board_put only what you saw or a card says. A refusal names the field: change it \
    and send it again.";

/// What an agent needs to judge another's hook.
const HOOK_HINT: &str = "Another agent wrote this idea; judge its opening before anything is \
    made. Read it with jeeta_ideas_get and what worked here with jeeta_ideas_hooks, then \
    jeeta_ideas_hook_score: total out of 100 with your criteria and why. Take one of its \
    hook_options as hook when that one is better. Be strict: an opening that would not stop \
    you gets a low score and a better one from you.";

/// What an agent needs to do one piece of the plan.
fn plan_hint(job: &social::outlook::PlanJob) -> String {
    use crate::usecases::social::outlook::PlanJob;
    let (what, idea) = match job {
        PlanJob::Move { .. } => (PLAN_MOVE_HINT, ""),
        PlanJob::Day(d) if d.soon => (PLAN_SOON_HINT, PLAN_IDEA_HINT),
        PlanJob::Day(d) if d.reel => (PLAN_REEL_HINT, PLAN_IDEA_HINT),
        PlanJob::Day(_) => (PLAN_DAY_HINT, PLAN_IDEA_HINT),
        PlanJob::Stories { .. } => (PLAN_STORIES_HINT, ""),
        PlanJob::Say { .. } => (PLAN_SAY_HINT, ""),
        PlanJob::Spare { .. } => (PLAN_SPARE_HINT, PLAN_IDEA_HINT),
    };
    format!("{PLAN_HINT}{what}{idea}")
}
const PLAN_HINT: &str = "This is yours to do in this run, even when your own instructions list \
    other steps: you keep the business's calendar filled weeks ahead, nobody else plans it. ";
const PLAN_DAY_HINT: &str = "Nothing goes out on `day` yet: write its idea with \
    jeeta_ideas_propose. Look at each of `files` with jeeta_studio_material_preview (good photos \
    nothing shows yet) and take one whose subject and season fit the day, as material_ids; format \
    feed_post, or carousel when several belong together. One you would not post (a finished \
    poster, someone else's brand or character, dark, cluttered, a season that has passed): mark it \
    with jeeta_studio_material_tag, quality unusable. When none fits, still write the idea and ask \
    for its photo in shoot: one or two plain sentences in English on what to film \
    with a phone, where from and how long, of something that happens at the business anyway. When \
    `spare` names ideas, give one of them the day with jeeta_ideas_plan instead. ";
const PLAN_SOON_HINT: &str = "Nothing goes out on `day` yet, and it is only days away: no shoot \
    comes in time. When `spare` names ideas, give one of them the day with jeeta_ideas_plan; \
    one that has a later day comes forward, unless it is about that later date. Else \
    look at each of `files` with jeeta_studio_material_preview (good photos nothing shows yet), \
    take one whose subject and season fit the day and write its idea with jeeta_ideas_propose: \
    format feed_post, material_ids that photo, no shoot. One you would not post (a finished \
    poster, someone else's brand or character, dark, cluttered, a season that has passed): mark it \
    with jeeta_studio_material_tag, quality unusable. When none fits, leave the day empty. ";
const PLAN_REEL_HINT: &str = "The week of `day` has no reel yet: write one for that day with \
    jeeta_ideas_propose, format reel. Its angle is a script, scene by scene with seconds: 0-3 s \
    what stops the thumb, then what is seen and said, then how it ends. Make it from a video in \
    the library when one can carry it (jeeta_studio_materials_list), else ask in shoot for those \
    scenes in plain sentences in English: what to film with a phone, where from and \
    how long, of something that happens at the business anyway. ";
const PLAN_IDEA_HINT: &str = "Before you write, read jeeta_strategy_knowledge_get (cards, topics, \
    voice) and jeeta_ideas_list (what is planned or was turned down). The idea says: title; angle \
    (what is seen and said); hook and at least one other opening in hook_options; basis (a number \
    measured here, a question customers asked, a trend seen); hypothesis_id (a topic with few \
    ideas in `topics`); purpose (one of `purposes_missing` when any: introduce, interest, sell); \
    theme (that of the month; without one choose it: a season, a day the audience waits for). \
    Another subject and product than the days around it. Invent no price, offer, date, customer \
    or way of working: every claim is on a card. A refusal says what to change: change it and send \
    it again.";
const PLAN_STORIES_HINT: &str = "Each of `days` needs a story: write one idea for each with \
    jeeta_ideas_propose, format story. On a day in `post_days` it sends people to that day's post \
    and may show the same photo; on another day it is one thing of its own: a customer's question \
    answered, a piece on the bench, before and after. One picture or a clip of at most 60 seconds \
    and a few words, not a repeat of the post's text, nothing that has to be tapped. Name in \
    material_ids a good photo there is; a story needs no shoot then. Read \
    jeeta_strategy_knowledge_get first; every claim is on a card.";
const PLAN_SAY_HINT: &str = "These ideas do not say what they are for or name no theme. Read each \
    with jeeta_ideas_get and say both with jeeta_ideas_plan, nothing else about it changes. \
    purpose: introduce (a stranger learns what the business does), interest (worth watching or \
    saving without buying), sell (asks for the order); a month holds all three, about half \
    interest and at most a third sell. theme: the same few words of the owner's language on every \
    idea of the month; `theme` when there is one, else choose it: a season, a day the audience \
    waits for, a topic of the cards.";
const PLAN_MOVE_HINT: &str = "What had to be filmed for these ideas has not come in time. Move \
    each with jeeta_ideas_plan to a free day at least 10 days ahead; its shoot stays asked for. \
    The day it leaves is offered to you as an empty one.";
const PLAN_SPARE_HINT: &str = "Write `missing` ideas without a day, kept for a day whose post falls \
    through: with jeeta_ideas_propose, each made of one of `files` (look at it first with \
    jeeta_studio_material_preview; mark one you would not post with jeeta_studio_material_tag, \
    quality unusable), on a subject that fits any week. ";

/// What the agent that writes to customers needs to ask one for a video and a word.
const THANKS_ASK_HINT: &str = "This is yours to do even when your own instructions list other \
    steps: the customer has had what they ordered for a few days, and the owner wants them asked. \
    Read the order with jeeta_sales_order_get and the conversation with \
    jeeta_inbox_messages_list. When something went wrong and is still open there, do not ask: \
    solve that first. Else write one short, warm message in their language with \
    jeeta_inbox_reply: thank them, ask for a short phone video or a photo of it in use and one \
    sentence on what they think, and say plainly that with their yes the business may show these \
    on its social media, website and ads for 12 months, and that a no is fine. Promise nothing in \
    return and never ask for a good review. Then record it with jeeta_sales_order_thanks (state \
    asked); nobody is asked twice. When the channel refuses the message, record state \
    unreachable and leave the owner a task with jeeta_inbox_tasks_create.";
/// What it needs once the customer has written back.
const THANKS_ANSWER_HINT: &str = "The customer has written since they were asked for a video and a \
    word about their order. Read it with jeeta_inbox_messages_list. When it answers that, record \
    it with jeeta_sales_order_thanks: state given with their words in review as they wrote them, \
    stars only when they gave a number, may_share true only when they said yes to being shown, \
    with that answer word for word in said; state refused when they said no. Files they sent: \
    only with that yes, take each with jeeta_inbox_message_media, store it with \
    jeeta_studio_file_upload, add it with jeeta_studio_material_add (origin real, every person \
    seen in depicts; a person of the business still decides on a file showing people or \
    children) and name them in material_ids: the permission is kept with each. Thank them in \
    the conversation. When the message is about something else, answer that and leave this.";
/// An order whose payment or approval came: move it on.
const ORDER_SETTLED_HINT: &str = "This is yours to do even when your own instructions list other \
    steps: what this order waited for at its stage was settled. Read it with \
    jeeta_sales_order_get and move it to its next stage with jeeta_sales_order_move when what \
    that stage is named for is true now: an order is delivered when it was handed over, not when \
    it was paid. When you cannot tell, leave the owner a task on journey_id with \
    jeeta_inbox_tasks_create: the order then rests.";
/// An order that has waited for days for a payment or an approval.
const ORDER_HELD_HINT: &str = "This is yours to do even when your own instructions list other \
    steps: this order has waited for days for what blocked_by names. Read it with \
    jeeta_sales_order_get and, when conversation_id is set, what the customer wrote with \
    jeeta_inbox_messages_list. When they already answered there, write the approval's answer down \
    (jeeta_approvals_answer) or record a payment you have proof of (jeeta_sales_order_pay). \
    Otherwise tell the owner what it waits for in a task on journey_id \
    (jeeta_inbox_tasks_create): the order then rests. Record nothing you only assume.";
/// An order nothing holds and nobody touched for days.
const ORDER_QUIET_HINT: &str = "This is yours to do even when your own instructions list other \
    steps: nothing holds this order, and nobody touched it for days. Read it with \
    jeeta_sales_order_get and, when conversation_id is set, what the customer wrote with \
    jeeta_inbox_messages_list. When what the next stage is named for has happened, move it with \
    jeeta_sales_order_move. When it only needs more time, leave a task on journey_id \
    (jeeta_inbox_tasks_create) due on the day it should be looked at again; when you cannot tell, \
    ask the owner there. The order then rests.";
/// What an agent needs to work the call queues.
const CALLS_DUE_HINT: &str = "This is yours to do even when your own instructions list other \
    steps: people wait to be called, and this workspace's voice bridge can carry your call. Read \
    the calling rules with jeeta_calls_policy_get, take one person with jeeta_calls_next (queue: \
    one of queues) and call them with jeeta_calls_place (mode agent, queue_item). Lead the call \
    to its end with jeeta_calls_listen and jeeta_calls_say and record it with jeeta_calls_end \
    before you take the next. A refused call goes back to its queue or is closed by itself: do \
    not try another way. When you cannot stay on a call in this run, take nobody and leave this \
    to an agent that can.";
/// What the agent that plans posts needs to give a finished version its time.
const FINAL_CHECK_HINT: &str = "This is yours to do even when your own instructions list other \
    steps: look at this scheduled post once more before it goes out, as a stranger who meets it in \
    the feed and as an editor who did not make it. Read it with jeeta_studio_slot_get (slot_id: \
    text, media, day), look at EVERY picture with jeeta_studio_material_preview (post.material_ids), \
    and read the owner's facts and prohibitions with jeeta_strategy_knowledge_get. It fails when: a \
    face, a head or the product is covered by text or cut at an edge (follow the four edges of each \
    picture: a base, feet or a roof that runs out of it is a cut); a picture is dark, blurred, \
    cluttered or was in a recent post (jeeta_social_own_posts); the pictures are not one series; a \
    word is misspelt; a hashtag or a link is written twice; it asks the reader for more than one \
    thing; it states a fact, a price, a date or a promise the cards do not hold; a shop is connected and its \
    price or stock of the product shown says otherwise; its link does not open, or opens something \
    else; it is out of \
    season on its day; an AI visual is not named as one or passes for a real product; it shows \
    someone's face, name, child or logo, or a protected character or brand, without a right to it. \
    Then call jeeta_social_post_check (note: at most 500 characters): good when you \
    would sign it, fix with what is wrong and what to do about it when you would not. One post at a \
    time: the note is about this one. With good, say in framing how the main thing of each picture \
    stands in it (whole, close_up, no_subject), and in alt_texts what each picture shows \
    (material_id: one or two plain sentences in the post's language) for people who cannot see it. \
    Do not wave a doubt through: a fix only sends the content back to be made again, and a post \
    planned without a content (the answer names no project_id) comes off the plan: plan a corrected \
    one for its time in the same run when you can. A file whose \
    share permission is shareable has the business's word that it may be shown: do not send a post \
    back to ask for that again. When the answer says held, this content is given up after three \
    tries and its day is empty: in the same run write a simpler idea for that day with \
    jeeta_ideas_propose (one good photo instead of several, or another photo; say in the angle what \
    went wrong) and open it with jeeta_ideas_start.";

/// What the agent that looks at the day a post goes out on needs.
const DAY_CHECK_HINT: &str = "This is yours to do even when your own instructions list other \
    steps: a post goes out today, so look at the day before it does. Search today's news of the \
    country the business sells in (this item is offered once a day). When the country mourns (a \
    declared day of mourning, a disaster, an attack, many dead) or the post would read as \
    mocking something that happened today, call jeeta_social_post_check with verdict wait and a \
    note that names the event and its source: every post agents planned for today moves three \
    days on and asks for a new time (one planned without a content comes off the plan). Politics, sports and ordinary bad news are no reason. \
    Otherwise call it with good and a note of what you searched.";

/// What the agent that looks at a post which is out needs.
const PUBLISHED_CHECK_HINT: &str = "This is yours to do even when your own instructions list other \
    steps: this post is out, so look at it once as its readers see it. Read its caption with \
    jeeta_social_own_post (published.capability_id, published.post_id), look at every picture with \
    jeeta_social_own_post_image (index from 0) and compare them with what was planned \
    (jeeta_studio_slot_get, slot_id). It is wrong when a picture is missing, cut, blurred or \
    another one, the pictures are out of order, the caption is cut, broken or misspelt, or it says \
    something the owner's facts (jeeta_strategy_knowledge_get) do not hold. A story has no \
    caption on the account: judge its picture alone. Then call \
    jeeta_social_post_check: good when it stands, fix with a note in English that \
    says what is wrong and whether to change or take down the post. Nothing is taken down for \
    you: the note goes to the people who run the business by email, so fix is for what they \
    would not want to leave up.";

const SOCIAL_SCHEDULE_HINT: &str = "A platform version of a finished content package has no \
    time yet. Read jeeta_social_versions_waiting: each version lists the accounts it can go out \
    on. Choose an account and a time and call jeeta_social_version_schedule (project_id, \
    version_id, capability_id, publish_at as an RFC 3339 time, request_key). The posting limits \
    apply as jeeta_studio_posts_list shows them under settings: the lead before a post, quiet \
    hours, the daily cap and the spacing between posts of an account, and the planning horizon. \
    A package with a publish_day was planned for that day: choose a time on it; when the limits \
    leave none there, move the idea first with jeeta_ideas_plan. good_hours names the hours worth \
    posting at on each account, best first (own_posts: what its own posts reached; most_accounts: \
    what holds elsewhere): take one of them unless the content or another post speaks against it. \
    A refusal names the limit: choose another time. Every account the version lists may be \
    scheduled: where its choice names a human_gate, the post waits after scheduling for the \
    owner (their approval, or TikTok's posting screen) and goes out once they have done it; \
    elsewhere it goes out at its time. The post goes out under the topic its choice names \
    (attribution); you choose none. A content a person asked for without naming an account may \
    go out on any account it lists. A version a person already scheduled, approved or passed on \
    TikTok's posting screen is theirs: never schedule it again or replace it.";

/// Whose work is offered to the caller, read once for every module. Assignment limits the offered
/// work, never a human's visibility or underlying permissions.
struct OfferedWork {
    agent: Option<(jt_tenancy::AgentConnectionId, Option<jt_tenancy::ApiKeyId>)>,
    /// An agent's own inbox is its own (`usecases::outside`).
    own: Option<String>,
    modules: Vec<super::modules::WorkspaceModule>,
}

impl OfferedWork {
    async fn read(r: &mut dyn TenantRepos, ctx: &Ctx) -> Result<OfferedWork, AppError> {
        let mut registry = super::modules::load(r).await?;
        registry.seat_copies_on_modules();
        let mut modules = registry.modules;
        let connection = ctx.agent_connection_id.filter(|id| !id.as_uuid().is_nil());
        let Some(connection) = connection else {
            return Ok(OfferedWork {
                agent: None,
                own: None,
                modules,
            });
        };
        let key = super::seats::key_of(r, ctx).await?;
        super::seats::release_absent(r, &mut modules, ctx.now).await?;
        Ok(OfferedWork {
            agent: Some((connection, key)),
            own: key.map(|k| super::outside::Who::Agent(k).node()),
            modules,
        })
    }

    fn installed(&self) -> Vec<String> {
        let installed = self.modules.iter().filter(|m| m.installed);
        installed.map(|m| m.blueprint.id.clone()).collect()
    }

    fn offers(&self, module: &str) -> bool {
        if super::outside::who(module).is_some() {
            return self.own.as_deref() == Some(module);
        }
        self.modules
            .iter()
            .find(|m| m.installed && m.blueprint.id == module)
            .is_some_and(|m| {
                self.agent
                    .is_none_or(|(agent, key)| super::seats::works(m, agent, key))
            })
    }
}
/// What the showcase waits for from whoever asks.
async fn showcase_items(deps: &Deps, ctx: &Ctx) -> Result<Vec<WorkItem>, AppError> {
    let (quotes, reviews) = super::showcase::waiting(deps, ctx).await?;
    let mut items = Vec::new();
    if quotes > 0 && ctx.permissions.contains(&Permission::CapabilitiesManage) {
        items.push(WorkItem {
            kind: WorkKind::ShowcaseQuotes { count: quotes },
            priority: 2,
            hint: "A quote on the showcase waits for this business (jeeta_showcase_list, quotes). \
                   With selling: true a person names the price \
                   of one in state asked (jeeta_showcase_quote_answer), and opens one in state \
                   accepted once its money is there (jeeta_showcase_quote_open). With selling: \
                   false and state answered they say yes or no to the price \
                   (jeeta_showcase_quote_decide)."
                .into(),
        });
    }
    if reviews > 0 {
        items.push(WorkItem {
            kind: WorkKind::ShowcaseReviews { count: reviews },
            priority: 2,
            hint: "Module versions wait for the showcase's reviewer (jeeta_showcase_reviews): the \
                   person lists each or refuses it with a reason (jeeta_showcase_review)."
                .into(),
        });
    }
    Ok(items)
}
/// The modules whose work `kind` is when it is offered (any one of them installed and offered is
/// enough); empty when none decides. The files' work falls to whoever holds files when the
/// library is not `installed`.
fn work_modules(kind: &WorkKind, installed: &[String]) -> Vec<&'static str> {
    let Some(module) = work_module(kind) else {
        return Vec::new();
    };
    let library = installed.iter().any(|m| m == super::modules::MATERIALS);
    match kind {
        WorkKind::StudioPostRequest { .. } => vec!["social", "ideas"],
        WorkKind::StudioMaterialProduction { .. } => vec!["content", "materials"],
        WorkKind::StudioShootRequest { .. } if !library => vec!["content", "ideas"],
        WorkKind::StudioMaterialAnalysis { .. } if !library => vec!["content", "social", "ads"],
        _ => vec![module],
    }
}

fn work_module(kind: &WorkKind) -> Option<&'static str> {
    use crate::ports::studio::ApprovalTarget;
    Some(match kind {
        WorkKind::StudioSlot { .. }
        | WorkKind::StudioPostRequest { .. }
        | WorkKind::SocialSchedule { .. }
        | WorkKind::SocialFinalCheck(_)
        | WorkKind::StudioApproval {
            target: ApprovalTarget::Slot(_),
        } => "social",
        WorkKind::StudioBudgetMove { .. }
        | WorkKind::AdsCampaignPlan { .. }
        | WorkKind::AdsBoost(_)
        | WorkKind::AdsCampaignReview { .. }
        | WorkKind::AdsCampaignProposal { .. }
        | WorkKind::AdsCampaignHeld { .. }
        | WorkKind::StudioApproval {
            target: ApprovalTarget::BudgetMove(_),
        } => "ads",
        WorkKind::IdeasPlanAhead(_)
        | WorkKind::IdeasBoard(_)
        | WorkKind::IdeasHookScore { .. }
        | WorkKind::IdeasOffer { .. } => "ideas",
        WorkKind::ReviewDue(_) => super::modules::RESULTS,
        WorkKind::StudioShootRequest { .. } | WorkKind::StudioMaterialAnalysis { .. } => {
            "materials"
        }
        WorkKind::StudioMaterialProduction { .. }
        | WorkKind::ContentArea { .. }
        | WorkKind::StudioModelsDeclare
        | WorkKind::ContentStepApproval { .. }
        | WorkKind::ContentEditConflict { .. }
        | WorkKind::ContentMaterialRequest { .. }
        | WorkKind::ContentAreaHeld { .. } => "content",
        _ => return None,
    })
}

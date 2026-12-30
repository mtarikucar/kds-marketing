//! `jeeta_work_pending`, `jeeta_work_checkin` and `jeeta_work_set_checkin_interval`: what is
//! pending for the workspace, the agent's check-in (an agent's call only, so it has no panel
//! twin) and how often the agent is expected to check in.
//!
//! Reading what is pending and checking in need `workspace.read`; setting the interval needs
//! `team.manage`.

use jt_app::ctx::Ctx;
use jt_app::ports::{MAX_AGENT_CHECKIN_INTERVAL_MINUTES, MIN_AGENT_CHECKIN_INTERVAL_MINUTES};
use jt_app::usecases::{Deps, work};
use jt_tenancy::Permission;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

use super::{NoArgs, ToolDef, args, to_json};
use crate::registry::{ToolFuture, schema_for};

pub(super) fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            use_case: "work.pending",
            description: "What is pending for the workspace, most urgent first: start here. \
                          rule (to an agent): how the list is to be worked. \
                          knowledge is {empty, revision, frame, derive_due}: the knowledge \
                          base's state (empty: no card has text yet, so whatever is planned or \
                          written is generic: see the item knowledge_empty; revision: what jeeta_strategy_frame_apply names as \
                          kb_revision; frame: the number of the frame in force; derive_due: \
                          posting or prospecting, the derivations a card change waits for). \
                          strategy is deprecated: missing without a frame, {approved: {number}} \
                          with one. Each item has a kind (knowledge_derive with kb_revision and \
                          part (to an agent with content.work for posting, prospects.work for \
                          prospecting: read jeeta_strategy_knowledge_get and apply with \
                          jeeta_strategy_frame_apply), knowledge_note with note_id and \
                          expected_revision (to an agent with any work permission: claim it \
                          with jeeta_strategy_note_claim and file it with \
                          jeeta_strategy_note_file), knowledge_proposal with proposal_id and \
                          knowledge_empty (to a person who keeps the knowledge base, and to an agent until cards were proposed), \
                          verify_capability with capability_id, name and stale, \
                          connect_connector and reconnect_connector with capability_id and name, \
                          voice_bridge_offline and phone_offline with capability_id, name and \
                          last_seen_at (its bridge does not report it: no evidence verifies it), \
                          inbound_events with count (up to 1000: unacknowledged events to read \
                          with jeeta_events_pending; listed only to a key that may acknowledge \
                          them, with capabilities.manage), studio_shoot_request with \
                          shoot_request_id (a material Studio needs, listed with \
                          jeeta_studio_shoot_list: tell the owner, who shoots it), \
                          studio_material_analysis with material_id, expected_revision and \
                          unfiled (to an agent with materials.work: claim, inspect the preview with \
                          your own tools, and complete or fail; unfiled true: a person uploaded it \
                          with no olay, so file it with the completion, reading \
                          jeeta_studio_olays_list; live leases and terminal results are omitted), \
                          studio_material_production with production_id and expected_revision \
                          (human-requested edit/crop/poster: claim and produce with your own tools, \
                          then upload a distinct AI result; no server generation), \
                          studio_post_request with post_request_id (plan posts from \
                          its materials and answer it with jeeta_studio_posts_propose), \
                          content_area with project_id, expected_revision, redo_note and studio \
                          (kind, mode, next: the node the studio expects next and why, \
                          requests, stale nodes, renders_due, edit and the effective models) (to \
                          an agent with content.work: a production area whose start time has \
                          come; take it with jeeta_content_area_claim and carry it to a \
                          package; it leaves the list while an agent holds it), \
                          ideas_plan_ahead with task, one small piece of the weeks ahead (day: an empty day \
                          and the photos that can fill it; stories; move: ideas whose shoot did not come in \
                          time; say: ideas without purpose or theme; spare): do each with \
                          jeeta_ideas_propose or jeeta_ideas_plan, as its hint says, \
                          ideas_board with task, one small piece of what the ideas are planned from \
                          (a trend to decide, a campaign, series, competitor or profile to write, \
                          the writing rules: jeeta_ideas_board, jeeta_ideas_board_put), \
                          ideas_hook_score with idea_id (another agent's opening to judge: \
                          jeeta_ideas_hook_score), \
                          review_due with review, from and to (a report or a repeated check \
                          whose day came: jeeta_results_review_open, then \
                          jeeta_results_review_write), \
                          studio_models_declare (to an agent key with content.work that never \
                          declared its generation models: jeeta_content_models_declare), \
                          social_schedule with project_id and version_id (to an agent with \
                          social.work: a finished platform version without a time; give it one \
                          with jeeta_social_version_schedule), \
                          social_final_check with slot_id, expected_revision and publish_at (to \
                          an agent with social.work: a scheduled post to look at once more \
                          before it goes out, or with published one that is out, to look at as its \
                          readers see it; answered with jeeta_social_post_check), content_material_request with \
                          project_id and request_id and content_area_held with project_id (to \
                          a person: a capture an agent asked for, and an area whose delivery \
                          was refused three times), \
                          declare_first_capability (with the verify and connect items, only \
                          to a key with capabilities.manage), research_due \
                          with task_id and remaining_today (research businesses for that task \
                          with your own tools and record them; to a key with prospects.work), \
                          prospects_to_score with count (new prospects to score under the \
                          frame's rubric), \
                          sales_order with order_id, stage, next, blocked_by and settled (to an \
                          agent with inbox.work: an order that can go on, or that nobody touched \
                          for days: jeeta_sales_order_get, jeeta_sales_order_move), \
                          calls_due with count and queues (to an agent with calls.work, while a \
                          voice bridge can carry its calls: jeeta_calls_next), \
                          community with task, record_id, conversation_id and count (comments, \
                          complaints, a crisis and looks that are due, as the hint says)), a priority \
                          (1 is the most urgent) and a hint saying what to do. No item asks you \
                          to redo what a person already approved. agent says when an agent was \
                          last seen, the \
                          check-in interval in minutes and whether the agent is overdue. \
                          [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<NoArgs>,
            run: pending,
        },
        ToolDef {
            use_case: "work.checkin",
            description: "Check in: call this on your own schedule, at least once per check-in \
                          interval (agent.interval_minutes, learned from your own check-ins), \
                          and the owner sees a warning when you are late. When a person gives \
                          you work in the panel and your key has a wake address, Jeeta also \
                          wakes you; call this first then too. Returns what is pending, as \
                          jeeta_work_pending does; act on the items. The check-in is recorded \
                          at most once an hour. Uploaded materials remain pending until an \
                          external agent claims and analyzes them; no server vision job runs. \
                          [risk: WRITE]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<NoArgs>,
            run: checkin,
        },
        ToolDef {
            use_case: "work.set_checkin_interval",
            description: "Set how often the workspace's agent is expected to check in, in \
                          minutes: 15 (a quarter hour) to 10080 (a week); a day unless set. \
                          An agent with enough check-ins of its own is judged by its own \
                          rhythm instead; this is the fallback. \
                          Returns the check-in state under the new interval: last_seen_at, \
                          interval_minutes and overdue. [risk: WRITE]",
            permissions: &[Permission::TeamManage],
            schema: schema_for::<IntervalArgs>,
            run: set_checkin_interval,
        },
    ]
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct IntervalArgs {
    /// Minutes between check-ins.
    #[schemars(range(min = MIN_AGENT_CHECKIN_INTERVAL_MINUTES, max = MAX_AGENT_CHECKIN_INTERVAL_MINUTES))]
    minutes: u32,
}

fn pending<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let NoArgs {} = args(raw)?;
        to_json(&work::pending(deps, ctx).await?)
    })
}

fn checkin<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let NoArgs {} = args(raw)?;
        to_json(&work::checkin(deps, ctx).await?)
    })
}

fn set_checkin_interval<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let IntervalArgs { minutes } = args(raw)?;
        to_json(&work::set_checkin_interval(deps, ctx, minutes).await?)
    })
}

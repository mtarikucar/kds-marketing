//! The panel's own steps, for agents: every use case that has a panel route and no tool of its
//! own, reached through three tools (`jeeta_panel_steps`, `jeeta_panel_read`, `jeeta_panel_do`).
//!
//! **The rule** (docs/adr/0003): whatever a person can do in the panel, a connected agent can do,
//! so nobody has to open the panel. Every `panel_only` row of the catalog is in [`STEPS`], or in
//! [`NOT_STEPS`] with the reason why no agent could take it; the architecture tests hold the
//! catalog to that.
//!
//! **Who decides.** A step marked [`Needs::Nothing`] is the agent's own to take. The others are a
//! person's decision: the agent asks them in its own conversation and quotes their answer
//! (`usecases::relay`). The tools that refuse an agent for the same reason (an approval, a phone
//! number no longer to be left alone) are taken through `jeeta_panel_do` too, by their own name.
//!
//! **How.** A step runs on the panel's own route ([`PanelSteps`]), so it does exactly what the
//! panel does, checks included; no rule is written twice.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::auth::Principal;
use crate::catalog::{self, Risk, UseCase};
use crate::ctx::Ctx;
use crate::error::AppError;

/// Who answers for a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Needs {
    /// Nobody: a reading, or housekeeping an agent does by itself.
    Nothing,
    /// The person's own yes.
    Person,
    /// The person's own yes and the money they agreed to.
    PersonAndAmount,
}

/// One panel step an agent may take.
#[derive(Clone, Copy, Debug)]
pub struct Step {
    /// The use case behind it.
    pub id: &'static str,
    /// What it does and what to mind, for the agent.
    pub about: &'static str,
    /// An example input, as JSON: `<material_id>` stands for an id, the rest reads as written.
    pub input: &'static str,
    pub needs: Needs,
}

const fn read(id: &'static str, about: &'static str, input: &'static str) -> Step {
    Step {
        id,
        about,
        input,
        needs: Needs::Nothing,
    }
}
/// Housekeeping: writing that decides nothing for the business.
const fn free(id: &'static str, about: &'static str, input: &'static str) -> Step {
    read(id, about, input)
}
const fn person(id: &'static str, about: &'static str, input: &'static str) -> Step {
    Step {
        id,
        about,
        input,
        needs: Needs::Person,
    }
}
const fn money(id: &'static str, about: &'static str, input: &'static str) -> Step {
    Step {
        id,
        about,
        input,
        needs: Needs::PersonAndAmount,
    }
}

/// Every panel step an agent may take, by area.
#[rustfmt::skip]
pub static STEPS: &[Step] = &[
    // Materials: what may be shared, and whose it is.
    person("studio.material_permission", "Say whether a real photo or video may be shared: permission is shareable, product_only (the product without the person) or not_shareable; consent says in a few words who agreed and how, without their name. Read the file first with jeeta_studio_material_get.", r#"{"material_id":"<material_id>","expected_revision":1,"permission":"shareable","consent":"the owner says the customer agreed in writing"}"#),
    person("studio.material_free", "Let a real file be used in any post (free true), or take that back.", r#"{"material_id":"<material_id>","expected_revision":1,"free":true}"#),
    person("studio.material_bind", "Move a file to an event (binding {kind: olay, olay_id}), to the general shelf ({kind: genel}) or to the unfiled ones ({kind: unfiled}).", r#"{"material_id":"<material_id>","expected_revision":1,"binding":{"kind":"genel"}}"#),
    person("studio.material_delete", "Delete a file for good; confirm must be true. It cannot be undone.", r#"{"material_id":"<material_id>","expected_revision":1,"confirm":true}"#),
    person("studio.material_intelligence_update", "Correct a file's description or its group (group_name null takes it out of its group).", r#"{"material_id":"<material_id>","expected_revision":1,"description":"A blue mug on a wooden table"}"#),
    person("studio.material_production_request", "Ask for a new file made from others: kind edit, crop or poster.", r#"{"request_key":"poster-1","kind":"poster","instructions":"A square poster with the mug in the middle","sources":[{"material_id":"<material_id>","expected_revision":1}]}"#),
    person("studio.olay_confirm", "Confirm an event an agent put down.", r#"{"olay_id":"<olay_id>","expected_revision":1}"#),
    person("studio.material_policy_set", "Set how early a special day is prepared, after how many days a file may be used again and how far a recap looks back, in days; ai_standalone: whether an AI picture may be a post by itself. The numbers replace the ones there.", r#"{"lead_days":21,"reuse_days":60,"recap_days":30,"ai_standalone":false}"#),
    person("studio.material_check_release", "Let a scheduled post go out although its files changed after it was approved: digest as the slot shows it.", r#"{"slot_id":"<slot_id>","expected_revision":1,"digest":"9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"}"#),
    person("studio.shoot_link_get", "The page a photographer opens to see and send what is wanted, if it is open.", "{}"),
    person("studio.shoot_link_open", "Open that page and get its link; renew true makes a new link and ends the old one.", r#"{"renew":false}"#),
    person("studio.shoot_link_close", "Close that page: its link stops working.", "{}"),

    // The special days and the posting rules.
    person("studio.calendar_set", "Add or change a special day or a season (kind special_day or season) of a year, or turn it off (enabled false). Everything is replaced: read jeeta_studio_calendar_list first.", r#"{"key":"opening_day","year":2027,"name":"Opening day","kind":"special_day","window_start":"2027-03-01","window_end":"2027-03-01","lead_days":14,"enabled":true}"#),
    person("content.special_day_skip", "Leave a special day out this year.", r#"{"key":"opening_day","year":2027}"#),
    person("studio.posting_policy_set", "The posting rules: how many a day, how far apart, the quiet hours, the weekly rhythm, paused accounts. Everything is replaced: read jeeta_social_accounts_list or content.posts first and send the whole of it with its revision.", r#"{"policy":{"quiet_start_hour":22,"quiet_end_hour":8,"post_days_per_week":5},"tz":"Europe/Istanbul","paused_capability_ids":[],"revision":0,"provider_scheduling":false}"#),
    person("social.account_pause", "Stop an account's posts (paused true) or let them go on; expected_revision is the posting rules' revision.", r#"{"capability_id":"<capability_id>","paused":true,"expected_revision":0}"#),

    // TikTok: every post is the person's own choice (TikTok's Content Sharing Guidelines).
    read("studio.tiktok_posting", "What a TikTok post needs before it goes out: the account, the privacy choices TikTok allows it now, the drafted text, the files to preview.", r#"{"slot_id":"<slot_id>"}"#),
    person("studio.tiktok_post", "Send one TikTok post. TikTok asks for the person's own choice for each post, never a default: show them the account's name, the files and the text, then ask who may see it (one of the choices studio.tiktok_posting lists), whether comments, duets and stitches are on, and whether it promotes their own brand (your_brand) or somebody else's (branded_content). Say too that by posting they agree to TikTok's Music Usage Confirmation (and its Branded Content Policy when branded_content is on). mode is direct_post, or draft to finish it in the TikTok app.", r#"{"slot_id":"<slot_id>","expected_revision":1,"post":{"mode":"direct_post","title":"The first mug of the year","privacy_level":"PUBLIC_TO_EVERYONE","allow_comment":true,"allow_duet":false,"allow_stitch":false,"disclose_commercial":true,"your_brand":true,"branded_content":false}}"#),
    read("studio.tiktok_metrics", "A published TikTok post's numbers.", r#"{"slot_id":"<slot_id>"}"#),

    // Studio: the person's side of a piece of content.
    read("content.tree", "The events, special days and what is made for each.", "{}"),
    read("content.analysis_queue", "The files still to be looked at.", "{}"),
    read("content.areas", "The pieces of content being made; scope open or done, olay_id an event's id or genel, archived true for the archived.", r#"{"scope":"open"}"#),
    read("content.studio_graph", "A piece of content as the Studio draws it, step by step.", r#"{"project_id":"<project_id>"}"#),
    read("content.studio_node", "One step of it in full, with the fingerprint an approval names.", r#"{"project_id":"<project_id>","node_id":"brief"}"#),
    person("content.studio_set", "Choose how a piece is made: mode, kind, aspects, models. Only what is sent changes.", r#"{"project_id":"<project_id>","expected_revision":1,"aspects":["9x16"]}"#),
    person("content.step_edit", "Write a step (1 to 9) in the person's own words (output or text), take or drop an agent's proposal for it (proposal accept or dismiss), or hand it back to the agents (unlock true).", r#"{"project_id":"<project_id>","step":2,"output":"A calm morning in the workshop"}"#),
    person("content.step_approve", "Approve a step as it stands; fingerprint from content.studio_node.", r#"{"project_id":"<project_id>","node_id":"brief","fingerprint":"f1"}"#),
    person("content.models_default_set", "Choose the usual AI model for a kind of work (null: none).", r#"{"expected_revision":0,"defaults":{}}"#),
    person("content.area_redo", "Send a piece of content back with what should change; node names one step, else the whole.", r#"{"project_id":"<project_id>","package_revision":1,"note":"Show the whole mug, nothing cut off"}"#),
    person("content.delivery_accept", "Accept a delivery that was sent back three times and now waits for a person.", r#"{"project_id":"<project_id>","expected_revision":1}"#),
    person("content.version_cancel", "Take a scheduled version off the plan.", r#"{"project_id":"<project_id>","version_id":"<version_id>","package_revision":1,"reason":"The shop is closed that day"}"#),
    person("studio.project_production", "Ask for one more file for a piece of content: kind edit, crop or poster.", r#"{"project_id":"<project_id>","expected_revision":1,"request_key":"crop-1","kind":"crop","instructions":"The same picture, upright","material_ids":["<material_id>"]}"#),
    read("content.posts", "The posts, planned and out, as the calendar lists them; filter, cursor, limit and, where several calendars stand, module_id of one are optional.", r#"{"limit":20}"#),
    read("content.post_get", "One of those posts in full, by its row_id.", r#"{"row_id":"slot-1"}"#),
    person("content.post_request", "Ask for a post in the person's own words, with files if they gave any.", r#"{"request_key":"ask-1","text":"A post about the winter opening hours","file_ids":[]}"#),
    person("content.own_make", "Put in a finished post of the person's own: their words and their files, as they are.", r#"{"request_key":"own-1","text":"We are open on Sunday","material_ids":["<material_id>"]}"#),
    person("content.files_add", "Hand in files somebody asked for: target {shoot_request_id}, {project_id, request_id}, {key, year} of a special day, or {project_id, node_id}.", r#"{"request_key":"files-1","target":{"kind":"need","shoot_request_id":"<shoot_request_id>"},"file_ids":["<file_id>"]}"#),
    person("content.post_dismiss", "Clear a post that did not go out from the list.", r#"{"row_id":"<slot_id>","expected_revision":1}"#),
    person("social.plan_link_get", "The page somebody outside opens to see the coming posts, if it is open.", "{}"),
    person("social.plan_link_open", "Open that page and get its link; may_approve lets whoever holds the link answer the posts that wait; renew ends the old link.", r#"{"renew":false,"may_approve":false}"#),
    person("social.plan_link_close", "Close that page: its link stops working.", "{}"),

    // Ads: money.
    money("ads.campaign_open", "Start an ad campaign with its whole budget (budget_minor in the currency's hundredths: 50000 is 500.00), its goal in words, start_at and end_at in RFC 3339, and the ad account.", r#"{"request_key":"spring-1","goal":"More messages from the city","budget_minor":50000,"start_at":"2027-03-01T09:00:00+03:00","title":"Spring","end_at":"2027-03-08T09:00:00+03:00"}"#),
    money("ads.campaign_approve", "Approve a proposed campaign and its budget as jeeta_ads_campaign_get shows them; tell the person both before asking.", r#"{"campaign_id":"<campaign_id>","expected_revision":1}"#),
    person("ads.campaign_decline", "Turn a proposed campaign down, saying why.", r#"{"campaign_id":"<campaign_id>","expected_revision":1,"reason":"Not this month"}"#),
    money("ads.campaign_update", "Change a campaign's whole budget (budget_minor) or its end (end_at; null: no end).", r#"{"campaign_id":"<campaign_id>","expected_revision":1,"budget_minor":80000}"#),
    money("ads.campaign_resume", "Let a stopped campaign spend again.", r#"{"campaign_id":"<campaign_id>","expected_revision":1}"#),
    person("ads.campaign_end", "End a campaign for good.", r#"{"campaign_id":"<campaign_id>","expected_revision":1}"#),
    person("ads.tax_set", "The tax added to what the ad platforms charge, in percent; null: none.", r#"{"tax_percent":20}"#),
    person("budget.stop", "Stop all spending (scope all) or one module's ({module}), or let it go on (stopped false).", r#"{"scope":{"module":"ads"},"stopped":true,"expected_revision":0}"#),

    // The knowledge base: what the business says of itself, and its limits.
    person("strategy.card_create", "Write a knowledge card in the person's own words; attachments are links or files.", r#"{"title":"Opening hours","body":"Every day 10:00 to 19:00"}"#),
    person("strategy.card_update", "Change a knowledge card.", r#"{"card_id":"<card_id>","expected_revision":1,"body":"Every day 10:00 to 20:00"}"#),
    person("strategy.card_check", "Say a card is still right (right true), who looks after it (owner, a member's user id) and how often (every_days).", r#"{"card_id":"<card_id>","right":true,"every_days":90}"#),
    person("strategy.card_archive", "Put a card away (archived true) or bring it back.", r#"{"card_id":"<card_id>","expected_revision":1,"archived":true}"#),
    person("strategy.card_history", "How a card changed.", r#"{"card_id":"<card_id>"}"#),
    person("strategy.rules_save", "The business's limits: what is never said or done, the ad and message budgets ({amount_minor, period}), whether posts wait for approval, the automatic replies. Everything is replaced: read jeeta_strategy_knowledge_get first and send back whatever should stay.", r#"{"expected_revision":0,"prohibitions":["Never promise a delivery date"],"post_approval":true}"#),
    person("strategy.goals_save", "The business's goals, the whole list: it replaces the one there.", r#"{"expected_revision":0,"items":["Five posts a week"]}"#),
    person("strategy.post_approval_set", "Whether one account's posts wait for a person's approval.", r#"{"capability_id":"<capability_id>","required":true,"expected_revision":0}"#),
    person("strategy.note_add", "Leave a note for the agents in the person's own words.", r#"{"request_key":"note-1","text":"We moved to a bigger workshop"}"#),
    person("strategy.note_withdraw", "Take back a note.", r#"{"note_id":"<note_id>","expected_revision":1}"#),
    person("strategy.proposal_accept", "Accept what an agent proposed for the knowledge base: a card, a goal, a rule. Read it to the person first (jeeta_strategy_knowledge_get).", r#"{"proposal_id":"<proposal_id>"}"#),
    person("strategy.proposal_skip", "Turn such a proposal down.", r#"{"proposal_id":"<proposal_id>"}"#),

    // Customers, calls, prospects.
    read("inbox.platforms", "The platforms conversations come from.", "{}"),
    read("inbox.message_story", "The story a customer answered or mentioned, as a file.", r#"{"message_id":"<message_id>"}"#),
    person("calls.line_test", "Ring the person's own phone to try the line; phone in international form.", r#"{"phone":"+905550000000"}"#),
    person("calls.line_confirm", "Say whether that test rang.", r#"{"rang":true}"#),
    person("calls.approve", "Let a planned call to a customer be made (approve true) or not.", r#"{"call_id":"<call_id>","approve":true}"#),
    free("prospects.message_draft", "Draft a first message to a prospect: channel email, sms, whatsapp or instagram. Nothing is sent.", r#"{"prospect_id":"<prospect_id>","channel":"email"}"#),

    // Results, design, the map.
    person("results.review_answer", "The person's answer to a review: their words, and how satisfied they are (satisfaction, 1 to 5).", r#"{"review_id":"<review_id>","text":"More about the workshop next month","satisfaction":4}"#),
    person("results.report_link", "Open or close the page that shows a report to whoever holds its link.", r#"{"review_id":"<review_id>","open":true}"#),
    read("design.file", "A design's file.", r#"{"file_id":"<file_id>"}"#),
    free("flow.canvas_set", "Where the map draws each module.", r#"{"canvas":{}}"#),
    read("flow.module_seat", "Who sits in a module and what its work is.", r#"{"module_id":"content"}"#),
    person("modules.records_read", "Read out what a module holds here, page by page, as it stands now: without table its tables with how many rows each has; with one a page of its rows (limit at most 1000), and next is the after of the next page. People and messages are in it. Works for Jeeta's own modules, those the business wrote and those from the store.", r#"{"module_id":"design","table":"designs","after":0,"limit":100}"#),
    person("modules.put_back", "Put a module back to what a snapshot of it holds. First read jeeta_modules_snapshot_check and show the person how many records come back, go back and are left. Nothing is deleted, sent or posted; the answer's undo is the snapshot that changes the changed records back (null: none changed); records that came back stay.", r#"{"snapshot_id":"<snapshot_id>"}"#),
    person("modules.version_set", "Keep one of Jeeta's own modules at an earlier version in this business, alone, or let it follow the newest again (version null). Read jeeta_modules_versions first and tell the person what the versions above it changed: that goes away until they let it go on. No record changes.", r#"{"module_id":"content","version":1}"#),
    person("modules.version_hold", "For the showcase's reviewer only: keep a module from being at a newer version than this in every business, or in one (workspace_id), or let it go on (version null). What is said for one business goes before what is said for everywhere, so a new version can be tried in a few first. reason is read by every business it holds. Answers every hold of the module.", r#"{"module_id":"content","version":1,"workspace_id":null,"reason":"Agents could not read the longer answer"}"#),
    free("modules.guide_close", "Close a module's first steps, or open them again.", r#"{"module_id":"content","closed":true}"#),

    // Accounts, agents, the workspace itself.
    read("connector.sign_ins", "The sign-ins waiting for somebody to choose their accounts (jeeta_connector_confirm_assets).", "{}"),
    person("connector.complete_oauth", "Finish connecting an account when the person signed in with the provider in a browser that is not signed in to Jeeta: the address the provider sent them to ends in /oauth/callback/<provider>?state=...&code=...; ask them to copy it here at once and take provider, state and code from it. Never ask for a password.", r#"{"provider":"meta","state":"s","code":"c"}"#),
    person("agents.wakes", "How each agent is called when work comes.", "{}"),
    person("agents.wake_set", "Set how an agent is called: kind claude_routine (routine_id, token) or webhook (url, secret).", r#"{"api_key_id":"<api_key_id>","kind":"webhook","url":"https://agent.example.com/wake","secret":"a-long-shared-secret"}"#),
    person("agents.wake_remove", "Stop calling an agent.", r#"{"api_key_id":"<api_key_id>"}"#),
    person("agents.wake_now", "Call an agent now.", r#"{"api_key_id":"<api_key_id>"}"#),
    read("billing.status", "Whether the workspace is paid for, and how to pay.", "{}"),
    person("billing.activate", "Activate the workspace with the code the person was given.", r#"{"code":"ABCD-EFGH-JKLM-NPQR"}"#),
    person("workspace.setup_save", "The first thirty days: start them, the welcome form's link ({open, renew}), the first call ({at, notes}), an account's safety, who runs a module, access_reviewed, keep_months, handed_over. Only what is sent changes.", r#"{"access_reviewed":true}"#),
    person("workspace.request_close", "Close somebody's request about their personal data; erase true erases the person for good.", r#"{"request_id":"<request_id>","erase":false}"#),
    person("workspace.forget_idle", "Erase the people past the time they are kept for, at most fifty, for good; confirm must be true.", r#"{"confirm":true}"#),
    person("workspace.handover", "What the handover package holds, in parts.", "{}"),
    person("workspace.handover_file", "One part of that package (from 1), a ZIP of at most 20 MB here; the files of a larger one are read one by one (jeeta_studio_materials_list, jeeta_studio_material_preview).", r#"{"part":1}"#),
];

/// The panel's other use cases without a tool, and why an agent has none: each is somebody else's
/// step, not the connected person's. By id, or by a prefix ending in `.`.
pub const NOT_STEPS: &[(&str, &str)] = &[
    (
        "auth.",
        "the person's own sign-in: an agent is connected already and never holds a password",
    ),
    (
        "workspace.switch",
        "a connection acts in one workspace: connect the agent to the other one too",
    ),
    (
        "workspace.customers",
        "a connection acts in one workspace: connect the agent to the other one too",
    ),
    (
        "team.accept_invite",
        "the invited person's own answer, with their own password",
    ),
    (
        "studio.file_stream",
        "a browser's upload: use jeeta_studio_file_upload_link",
    ),
    (
        "studio.file_stream_abort",
        "a browser's upload: use jeeta_studio_file_upload_link",
    ),
    (
        "plan.",
        "the page of whoever holds the plan's link, outside the workspace",
    ),
    (
        "shoot.",
        "the page of the photographer who holds the link, outside the workspace",
    ),
    (
        "report.page",
        "the page of whoever holds a report's link, outside the workspace",
    ),
    (
        "workspace.intake",
        "the page of the business that fills in the welcome form, outside the workspace",
    ),
    (
        "workspace.intake_send",
        "the page of the business that fills in the welcome form, outside the workspace",
    ),
    ("calls.bridge.", "the phone bridge's own key"),
    ("devices.bridge.", "the device bridge's own key"),
    ("devices.pair.", "a device bridge that has no key yet"),
    (
        "platform.",
        "the platform operator's console, not a workspace's",
    ),
    (
        "ops.health",
        "the platform operator's console, not a workspace's",
    ),
];

/// The money `input` sets, in hundredths: whoever carries it out names it (`person.amount`).
/// Any field ending in `_minor` counts, however deep.
pub fn sets_money(input: &Value) -> bool {
    match input {
        Value::Object(fields) => fields.iter().any(|(name, v)| {
            (name.ends_with("_minor") && v.as_i64().is_some_and(|n| n > 0)) || sets_money(v)
        }),
        Value::Array(items) => items.iter().any(sets_money),
        _ => false,
    }
}

/// Whether `id` with `input` spends the person's money, so their answer names the amount.
pub fn spends(id: &str, needs: Needs, input: &Map<String, Value>) -> bool {
    needs == Needs::PersonAndAmount
        || (id == "studio.approve"
            && input
                .get("target")
                .is_some_and(|t| t.to_string().contains("budget_move")))
        || input
            .iter()
            .any(|(name, v)| sets_money(&json!({ name.as_str(): v })))
}

/// The one sum `input` sets by itself, in hundredths, if it does.
pub fn sum_of(input: &Map<String, Value>) -> Option<i64> {
    [
        "budget_minor",
        "daily_budget_minor",
        "amount_minor",
        "price_minor",
    ]
    .iter()
    .find_map(|name| input.get(*name)?.as_i64())
    .filter(|n| *n > 0)
}

/// The step of use case `id`.
pub fn find(id: &str) -> Option<&'static Step> {
    STEPS.iter().find(|s| s.id == id)
}

/// Why use case `id` is nobody's step here, if it is one of [`NOT_STEPS`].
pub fn why_not(id: &str) -> Option<&'static str> {
    NOT_STEPS
        .iter()
        .find(|(name, _)| *name == id || (name.ends_with('.') && id.starts_with(name)))
        .map(|(_, why)| *why)
}

/// What one call names: a panel step, or a tool that is a person's to run.
#[derive(Clone, Copy, Debug)]
pub enum Named {
    Panel(&'static UseCase, &'static Step),
    Tool(&'static UseCase, &'static str),
}

/// The step an agent called `name`: a step's id, a tool's name, or a tool's use case id.
///
/// `NOT_FOUND` otherwise, with the reason when it is one of [`NOT_STEPS`].
pub fn named(name: &str) -> Result<Named, AppError> {
    if let Some(step) = find(name) {
        let uc = catalog::find(step.id)
            .ok_or_else(|| AppError::internal("a panel step without a use case"))?;
        return Ok(Named::Panel(uc, step));
    }
    let uc = catalog::find(name).or_else(|| catalog::by_mcp_tool(name));
    if let Some(uc) = uc
        && !uc.id.starts_with("panel.")
        && let Some(tool) = uc.mcp_tool
    {
        return Ok(Named::Tool(uc, tool));
    }
    let shown: String = name.chars().take(80).collect();
    let mut details = json!({ "step": shown, "next": "list the steps with jeeta_panel_steps" });
    if let Some(why) = why_not(name) {
        details["why"] = json!(why);
    }
    Err(AppError::not_found_with("no such step", details))
}

/// Which steps to list: all, one area's (`ads`), or one.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ListInput {
    pub area: Option<String>,
    pub step: Option<String>,
}

/// `jeeta_panel_steps`: the steps of [`STEPS`] an agent may take on `allowed` addresses, each with
/// its example input, and what no agent can do with why.
pub fn list(input: &ListInput, allowed: impl Fn(&str) -> bool) -> Result<Value, AppError> {
    if let Some(name) = &input.step {
        named(name)?;
    }
    let area = |id: &str| id.split('.').next().unwrap_or_default().to_owned();
    let steps: Vec<Value> = STEPS
        .iter()
        .filter(|s| allowed(s.id))
        .filter(|s| input.area.as_ref().is_none_or(|a| *a == area(s.id)))
        .filter(|s| input.step.as_ref().is_none_or(|n| n == s.id))
        .map(|s| {
            let example: Value = serde_json::from_str(s.input).unwrap_or_default();
            let risk = catalog::find(s.id).map(|uc| uc.risk);
            json!({
                "step": s.id, "about": s.about, "input": example, "needs": s.needs, "risk": risk,
                "run_with": if risk == Some(Risk::Read) && s.needs == Needs::Nothing { "jeeta_panel_read" } else { "jeeta_panel_do" },
            })
        })
        .collect();
    let mut out = json!({ "steps": steps });
    if input.area.is_none() && input.step.is_none() {
        out["areas"] = json!(
            STEPS
                .iter()
                .map(|s| area(s.id))
                .collect::<std::collections::BTreeSet<_>>()
        );
        out["not_here"] = NOT_STEPS
            .iter()
            .map(|(id, why)| json!({ "id": id, "why": why }))
            .collect();
    }
    Ok(out)
}

/// Who a step runs for: the context its use case checks, and the same person as the panel's
/// session would name them.
#[derive(Clone, Debug)]
pub struct Caller {
    pub ctx: Ctx,
    pub principal: Principal,
}

/// What a panel step answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Json(Value),
    File { mime: String, bytes: Vec<u8> },
}

/// Runs a panel step on the panel's own route: implemented by the panel's HTTP adapter.
#[async_trait]
pub trait PanelSteps: Send + Sync {
    /// The answer of `use_case`'s panel route to `input` for `caller`: the names its path has are
    /// taken from `input`, the rest is the query of a reading, else the body.
    async fn run(
        &self,
        use_case: &'static UseCase,
        caller: Caller,
        input: Map<String, Value>,
    ) -> Result<Answer, AppError>;
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::catalog::CATALOG;

    /// The rule: a panel step without a way for an agent fails here.
    #[test]
    fn whatever_the_panel_does_an_agent_can_do() {
        let missing: Vec<&str> = CATALOG
            .iter()
            .filter(|uc| uc.panel_only)
            .map(|uc| uc.id)
            .filter(|id| find(id).is_none() && why_not(id).is_none())
            .collect();
        assert!(
            missing.is_empty(),
            "a connected agent has no way to do {missing:?}: give each a tool, or a row in \
             panel_steps::STEPS (docs/adr/0003)"
        );
    }

    #[test]
    fn every_step_is_a_panel_row_said_once() {
        let mut seen = BTreeSet::new();
        for step in STEPS {
            assert!(seen.insert(step.id), "{} is listed twice", step.id);
            let uc = catalog::find(step.id).unwrap_or_else(|| panic!("no use case {}", step.id));
            assert!(uc.panel_only, "{} has a tool of its own", step.id);
            assert!(why_not(step.id).is_none(), "{} is refused too", step.id);
            assert!(
                serde_json::from_str::<Map<String, Value>>(step.input).is_ok(),
                "{}: its example is no JSON object",
                step.id
            );
        }
        for (name, _) in NOT_STEPS {
            assert!(
                CATALOG
                    .iter()
                    .any(|uc| uc.panel_only && why_not(uc.id).is_some() && uc.id.starts_with(name)),
                "{name} names no panel-only use case"
            );
        }
    }

    #[test]
    fn what_spends_or_deletes_is_never_an_agents_own() {
        for step in STEPS {
            let risk = catalog::find(step.id).unwrap().risk;
            match risk {
                Risk::Spend | Risk::Destructive => {
                    assert_ne!(step.needs, Needs::Nothing, "{}", step.id);
                }
                Risk::Read | Risk::Write => {}
            }
        }
        let own: BTreeSet<&str> = STEPS
            .iter()
            .filter(|s| s.needs == Needs::Nothing)
            .map(|s| s.id)
            .filter(|id| catalog::find(id).unwrap().risk != Risk::Read)
            .collect();
        assert_eq!(
            own,
            BTreeSet::from([
                "flow.canvas_set",
                "modules.guide_close",
                "prospects.message_draft",
            ])
        );
    }

    #[test]
    fn a_name_finds_its_step_its_tool_or_the_reason_there_is_none() {
        assert!(matches!(
            named("ads.campaign_approve"),
            Ok(Named::Panel(..))
        ));
        for name in ["studio.approve", "jeeta_studio_approve"] {
            assert!(
                matches!(named(name), Ok(Named::Tool(_, "jeeta_studio_approve"))),
                "{name}"
            );
        }
        let e = named("auth.login").unwrap_err();
        assert_eq!(e.code, crate::error::ErrorCode::NotFound);
        assert!(e.details["why"].as_str().unwrap().contains("sign-in"));
        assert!(
            named("panel.do").is_err(),
            "a step never runs the tool of steps"
        );
        assert!(named("nothing.like_it").unwrap_err().details["why"].is_null());
    }
}

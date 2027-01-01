//! Tenant-owned, declarative modules. Installation is navigation/configuration, never an
//! execution permission, credential grant, or cancellation of existing jobs.
use super::{Deps, ledger_entry};
use crate::{
    ctx::Ctx,
    error::AppError,
    ports::{ApiKeyStatus, TenantRepos},
};
use jt_capability::{CapabilityId, StoredStatus, missing_requirements};
use jt_tenancy::{AgentConnectionId, MembershipStatus, Permission, UserId};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

/// The strategy: the one module every workspace has and cannot remove.
pub const STRATEGY: &str = "strategy";
/// The four modules the Growth Studio was split into (design
/// `2026-11-10-uc-modul-ve-panel-iskeleti-design.md` §4.4).
pub const CONTENT: &str = "content";
pub const SOCIAL: &str = "social";
pub const ADS: &str = "ads";
/// The library `content`, `social` and `ads` share; each of them works without it.
pub const MATERIALS: &str = "materials";
/// Ideas and campaigns (design `module-graph`, 2026-12-11): the Studio planner's weekly slots, put
/// down as idea records the content studio works from.
pub const IDEAS: &str = "ideas";
/// Past results (design `module-graph`, 2026-12-11): the measurements of posts and campaigns and
/// what each taught the planner, put down as learning records.
pub const RESULTS: &str = "results";
/// The conversations: messages and the comments under the posts, in one list.
pub const INBOX: &str = "inbox";
/// The comment answerer's id, until the inbox took its work over (owner 2026-12-30). A stored
/// registry that still holds it is read with everything it had in the inbox ([`into_inbox`]).
const ANSWERER: &str = "replies";
/// The builtin entries retired from the catalog (owner 2026-12-18): Kişiler is the inbox's own
/// contact list, and the daily content agent's note (`brief`) is an input of the ideas any
/// connected module or agent gives. A stored registry that still holds them drops them when read
/// (`resolve`); their records stay.
pub const RETIRED: &[&str] = &["people", "daily"];
/// The design module (`usecases::design`): parts built by an agent with a CAD engine of its own.
/// A workspace installs it itself: one that predates the registry never had it, so its legacy
/// flag does not install it (`resolve`).
pub const DESIGN: &str = "design";
/// The sales and order module (`usecases::sales`): what happens after a sale, through the
/// workspace's own stages. A workspace installs it itself, like the design module.
pub const SALES: &str = "sales";
pub const CALLS: &str = "calls";
pub const OUTREACH: &str = "outreach";
pub const PROSPECTS: &str = "prospects";
/// The modules a registry older than the materials library had it with: such a registry gets it
/// (and what came later beside it) when it is read. An installation brings nothing with it: every
/// module works alone (owner 2026-12-22).
const HAD_MATERIALS: &[&str] = &[CONTENT, SOCIAL, ADS];
/// Whether removing `module` stops it (owner 2026-12-18, one rule for every module): while it is
/// removed the gate refuses its use cases (`MODULE_NOT_INSTALLED`), the scheduled jobs that do
/// its work skip the workspace (`jobs::Job::module`) and its lines are off the map. What comes in
/// from outside (webhooks, polls) is still kept. Only the knowledge base, which cannot be removed,
/// never stops; the design module's use cases are refused until a workspace installs it.
pub fn stops_when_removed(module: &str) -> bool {
    module != STRATEGY
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blueprint {
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: String,
    pub requirements: Vec<String>,
    pub workflow: Vec<String>,
    #[serde(default)]
    pub builtin: bool,
    /// The record kinds the module takes in (`usecases::flow::KINDS`): the graph draws an edge
    /// into it from every installed module that produces one of them. Left out when empty, so a
    /// registry that declares nothing reads as the release before wrote it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub consumes: Vec<String>,
    /// The record kinds the module puts out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub produces: Vec<String>,
    /// The formats of the kinds the module brings that are not Jeeta's own
    /// (`usecases::formats`): what a record of each must carry. A kind it brings without one is
    /// free.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub formats: Vec<super::formats::Format>,
    /// What its maker answers to the questions every module answers (`usecases::quality`), by
    /// question. Jeeta's own modules answer in code.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub answers: super::quality::Answers,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModuleConfig {
    pub brief: String,
    pub agent_ids: Vec<AgentConnectionId>,
    pub capability_ids: Vec<CapabilityId>,
    /// Who sits in the module's worker place (`usecases::seats`): `agent:<key id>` or
    /// `src:<capability id>`, put there and taken off on the map (`flow.wire`) only; a module
    /// update keeps it as it is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seat: Vec<String>,
    /// What the module is there to achieve in this workspace and the number it is judged by
    /// (owner 2026-12-20). The person's own words: Jeeta shows them and hands them to whoever
    /// works the module; it does not compute the number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<Goal>,
    /// The member who answers for the module's work, the agents' included (owner 2026-12-20).
    /// Naming one grants nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<UserId>,
    /// The documents that say how this job is done here: a guide, a contract template, a brand
    /// book. Links only; whoever works the module opens them itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<DocLink>,
    /// The module's own numbered rules, by key (the ideas module's `min_hook_score`, …): each is
    /// written by its module's own tool; a module update keeps them as they are.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub rules: BTreeMap<String, i64>,
}
impl ModuleConfig {
    /// Adds what `other` was set to; what stands here wins where only one can.
    fn take_over(&mut self, other: ModuleConfig) {
        fn add<T: PartialEq>(to: &mut Vec<T>, from: Vec<T>) {
            for v in from {
                if !to.contains(&v) {
                    to.push(v);
                }
            }
        }
        if self.brief.trim().is_empty() {
            self.brief = other.brief;
        } else if !other.brief.trim().is_empty() {
            self.brief = format!("{}\n\n{}", self.brief.trim_end(), other.brief);
        }
        // An empty place is open to every agent, so it stays open; whoever a person seated here
        // keeps the seat, and shares it with those seated there.
        if !self.agent_ids.is_empty() || !self.seat.is_empty() {
            add(&mut self.agent_ids, other.agent_ids);
            add(&mut self.seat, other.seat);
        }
        add(&mut self.capability_ids, other.capability_ids);
        add(&mut self.links, other.links);
        self.links.truncate(MAX_LINKS);
        self.goal = self.goal.take().or(other.goal);
        self.owner = self.owner.or(other.owner);
        for (key, value) in other.rules {
            self.rules.entry(key).or_insert(value);
        }
    }
}
/// A module's goal: what it must achieve, the measure it is judged by and the value aimed at.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Goal {
    /// What the module must achieve, in a sentence.
    #[serde(default)]
    pub text: String,
    /// The number it is judged by ("first reply time").
    #[serde(default)]
    pub measure: String,
    /// The value aimed at ("15 min").
    #[serde(default)]
    pub target: String,
}
impl Goal {
    fn is_empty(&self) -> bool {
        [&self.text, &self.measure, &self.target]
            .iter()
            .all(|v| v.trim().is_empty())
    }
}
/// A document linked to a module.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocLink {
    pub title: String,
    pub url: String,
}
/// At most this many documents on one module.
pub const MAX_LINKS: usize = 20;
/// Which of the newer parts of a configuration an update leaves as they are: a caller that
/// writes only the brief and the bindings (an agent with an older picture of the tool) must not
/// wipe the goal, the owner or the documents a person set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Keep {
    pub goal: bool,
    pub owner: bool,
    pub links: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceModule {
    pub blueprint: Blueprint,
    pub installed: bool,
    pub required: bool,
    pub config: ModuleConfig,
    pub revision: u32,
}
#[derive(Clone, Debug, Serialize)]
pub struct ModulesOut {
    /// The modules in the menu, in order (`modules.pin`).
    pub pinned: Vec<String>,
    /// Jeeta's own modules that only the showcase offers and that are not installed here.
    pub shelf: Vec<String>,
    pub modules: Vec<WorkspaceModule>,
    pub catalog: Vec<Blueprint>,
    /// Per module id: whether the workspace's connected capabilities meet its requirements
    /// (spec 2026-11-10-module-capability-gating-design.md).
    pub availability: BTreeMap<String, Availability>,
}
/// Whether a module's capability requirements are met, and which are not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Availability {
    pub ready: bool,
    /// The unmet requirement expressions, in their canonical text.
    pub missing: Vec<String>,
}
#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct InstallInput {
    pub blueprint: Option<Blueprint>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateInput {
    pub config: ModuleConfig,
    pub revision: u32,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct Registry {
    #[serde(default)]
    legacy: bool,
    #[serde(default)]
    pub(crate) modules: Vec<WorkspaceModule>,
    /// The links a person took off the map (`flow.wire`): nothing flows from `from` to `to`
    /// along the shared records, and the graph draws no edge between them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) cuts: Vec<Cut>,
    /// The links a person put on the map between modules that shared no kind (`flow.wire`):
    /// `to` takes `kind` from `from` on top of what its own work reads. Records of the kind reach
    /// its inbox for its agents.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) links: Vec<Link>,
    /// How a person arranged the map (`flow.canvas_set`): boxes' places, groups, hidden boxes and
    /// the bends of the lines. The panel's own document; the server only keeps it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) canvas: Option<serde_json::Value>,
    /// The record types the workspace defined (`usecases::topics`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) types: Vec<super::topics::TypeDef>,
    /// The topics it opened beside each type's default one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) topics: Vec<super::topics::TopicDef>,
    /// The inputs and outputs a person or an agent added to modules (`flow.port_set`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) ports: Vec<super::topics::Port>,
    /// Its services, with who answers each (`usecases::services`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) services: Vec<super::services::ServiceDef>,
    /// The modules that stand in everybody's menu here, in order ([`pin`]). `None` until somebody
    /// chose: the daily ones stand there ([`Registry::pinned`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pinned: Option<Vec<String>>,
    /// The version each module stays at here (`usecases::releases`); one that is not named is at its
    /// newest.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) versions: BTreeMap<String, u32>,
    /// On which of a module's topics a source linked to it stands (`usecases::places`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) places: Vec<super::places::Place>,
    /// The views of the map somebody saved (`usecases::flow_views`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) views: Vec<super::flow_views::ViewDef>,
}

/// A link a person put on the map: `to` takes `kind` from `from`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub from: String,
    pub to: String,
    pub kind: String,
}

/// A link taken off the map, from one module to another: every kind, or `topic` alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cut {
    pub from: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
}

/// The builtin modules most businesses never need: they stand in the showcase until somebody adds
/// them, and are offered nowhere else (owner 2026-12-29). An installed one is like any other.
const SHELF: [&str; 2] = ["calls", DESIGN];

/// The modules worked in every day, first in the menu while nobody chose.
const DAILY: [&str; 5] = ["inbox", "social", "content", "prospects", "sales"];

impl Registry {
    /// The registry of a room of this workspace (`usecases::copies`): `only` is installed there,
    /// beside the knowledge base every workspace has, with the record types and topics defined here
    /// and the inputs and outputs given to the module, without which its records have no shape.
    pub(crate) fn with_only(&self, only: Blueprint) -> Result<Registry, AppError> {
        let mut r = resolve(None)?;
        r.types.clone_from(&self.types);
        r.topics.clone_from(&self.topics);
        r.ports = self
            .ports
            .iter()
            .filter(|p| p.module == only.id)
            .cloned()
            .collect();
        match r.modules.iter_mut().find(|m| m.blueprint.id == only.id) {
            Some(m) => m.installed = true,
            None => r.modules.push(WorkspaceModule {
                blueprint: only,
                installed: true,
                required: false,
                config: ModuleConfig::default(),
                revision: 1,
            }),
        }
        Ok(r)
    }

    /// The module `id`, while it is installed; else `MODULE_NOT_INSTALLED`.
    pub(crate) fn installed(&self, id: &str) -> Result<&WorkspaceModule, AppError> {
        self.modules
            .iter()
            .find(|m| m.installed && m.blueprint.id == id)
            .ok_or_else(|| AppError::module_not_installed(id))
    }

    /// The modules in the menu, in order: the ones chosen, without those no longer installed, or
    /// at most five while nobody chose.
    fn pinned(&self) -> Vec<String> {
        let installed = |id: &str| {
            self.modules
                .iter()
                .any(|m| m.installed && m.blueprint.id == id)
        };
        if let Some(chosen) = &self.pinned {
            return chosen.iter().filter(|id| installed(id)).cloned().collect();
        }
        let rest = self
            .modules
            .iter()
            .filter(|m| !m.required)
            .map(|m| m.blueprint.id.as_str())
            .filter(|id| !DAILY.contains(id));
        DAILY
            .into_iter()
            .chain(rest)
            .filter(|id| installed(id))
            .take(DAILY.len())
            .map(str::to_owned)
            .collect()
    }

    /// Whether a person took the whole link from `from` to `to` off.
    pub(crate) fn is_cut(&self, from: &str, to: &str) -> bool {
        self.cuts
            .iter()
            .any(|c| c.from == from && c.to == to && c.topic.is_none())
    }

    /// Whether `topic` does not go from `from` to `to`: it, or the whole link, was taken off.
    pub(crate) fn is_topic_cut(&self, from: &str, to: &str, topic: &str) -> bool {
        self.cuts
            .iter()
            .any(|c| c.from == from && c.to == to && c.topic.as_deref().is_none_or(|t| t == topic))
    }

    /// Puts back what was taken off from `from` to `to`: everything, or `topic` (a whole link
    /// taken off comes back whole). Whether anything was.
    pub(crate) fn restore(&mut self, from: &str, to: &str, topic: Option<&str>) -> bool {
        let before = self.cuts.len();
        self.cuts.retain(|c| {
            !(c.from == from
                && c.to == to
                && (topic.is_none() || c.topic.is_none() || c.topic.as_deref() == topic))
        });
        self.cuts.len() < before
    }

    /// Whether a person linked `from` to `to` on the map.
    pub(crate) fn is_linked(&self, from: &str, to: &str) -> bool {
        self.links.iter().any(|l| l.from == from && l.to == to)
    }

    /// Whether `kind` goes from builtin `from` to builtin `to` by what a person added: a link
    /// between them, or an input or output on its topic.
    pub(crate) fn is_added(&self, from: &str, to: &str, kind: &str) -> bool {
        use super::flow::Side;
        self.is_linked(from, to)
            || self.port(to, kind, Side::Input).is_some()
            || self.port(from, kind, Side::Output).is_some()
    }
}

/// Builtin screens are an adapter catalog, not an allowlist for tenant-defined disciplines.
pub fn catalog() -> Vec<Blueprint> {
    [
        (
            INBOX,
            "Inbox",
            "Messages and comments in one list: answer them, follow them up, settle complaints.",
            // Messages come with a message line, comments with a social account.
            vec!["messaging|social_account"],
            vec![
                "Take what waits: jeeta_inbox_pending lists the messages and comments that need an answer, the replies held for approval, the tasks and what is overdue.",
                "Read it: jeeta_inbox_context gives the conversation, the person, the history and the knowledge base.",
                "Answer: jeeta_inbox_reply answers a message or a comment. A person approves a held reply; take back a draft you gave up with jeeta_inbox_public_discard. When unsure, leave a note with jeeta_inbox_notes_add and leave it to a person.",
                "Follow up: open a task with jeeta_inbox_tasks_create, close the conversation with jeeta_inbox_close. A commenter who wants to buy goes on in the same conversation.",
                "Settle comments that need no answer: jeeta_inbox_public_mark_handled (no reply needed, spam, duplicate, answered elsewhere); hide an improper one with jeeta_inbox_public_hide. Deleting is a person's.",
                "Label: jeeta_inbox_public_label says what each comment is (question, praise, complaint, sale, spam, abuse). A complaint opens its own case; the system hides spam and abuse.",
                "Watch complaints and crises: jeeta_inbox_community_get has them with the saved replies; write a complaint heard elsewhere or a job left to a phone with jeeta_inbox_community_open, move it on with jeeta_inbox_community_update, and say what you looked at with jeeta_inbox_community_check. A person closes them.",
            ],
        ),
        (
            // The knowledge base (design 2026-11-19 §4.12); the id stays `strategy`.
            "strategy",
            "Knowledge base",
            "Everything the agents know about your business.",
            vec![],
            vec![
                "Read the knowledge: the person writes the cards, rules and goals on the Knowledge base page; read them with jeeta_strategy_knowledge_get at the start of every run and follow them.",
                "File the note: take a note the person wrote to the agents with jeeta_strategy_note_claim, write what they ask into a card, rule or goal with jeeta_strategy_note_file; if you cannot, leave it with jeeta_strategy_note_release.",
                "Update the frame: when the cards change, work out the audience, the topics and the prospect criteria again and apply them with jeeta_strategy_frame_apply.",
                "Suggest what you learned: suggest what the person did not say but the work taught you with jeeta_strategy_proposal_create; nothing changes until the person adds it.",
            ],
        ),
        (
            RESULTS,
            "Past results",
            "What each ad, post and channel really brought, and what each one taught.",
            vec![],
            vec![
                "Know the goal: jeeta_results_goal_get says what the business measures by (revenue, sales, forms, conversations), the smallest sample and how many days it compares; if there is no goal, set one with jeeta_results_goal_set.",
                "See what came in: jeeta_results_pending counts the result and sale records that wait; if no module is connected, give the numbers you have as result or sale records with jeeta_flow_give.",
                "Compare: jeeta_results_compare puts every ad, post and channel side by side with its spend, results, sales and revenue; the leader comes only from the sources whose sample is large enough.",
                "Learn: write what was learned with jeeta_results_insight_write (it becomes a learning record that connected modules take); it is refused for a source with a small sample (small_sample), so wait. For what formats and hours taught there is jeeta_studio_judgment_record too.",
                "Report and review: open the report or review that is due (jeeta_results_reviews, due) with jeeta_results_review_open, look into it, then write it with jeeta_results_review_write; the system reads the numbers, you write the reason and the decision.",
                "Finish: mark the records you read with jeeta_flow_ack.",
            ],
        ),
        (
            IDEAS,
            "Ideas and campaigns",
            "From the knowledge base, past results and daily notes to the week's content ideas.",
            vec![],
            vec![
                "Read: read the knowledge base (jeeta_strategy_knowledge_get), what was learned (jeeta_studio_learned) and the records that came in (jeeta_flow_records: daily notes, trends, results).",
                "Plan the week's ideas: each idea with a goal of one sentence, a channel and a format; do not repeat an idea.",
                "Hand over the ideas: leave an idea as an idea record with jeeta_flow_emit (connected modules take it; with none connected it stays here), answer a post request with jeeta_studio_posts_propose, ask for a real shoot with jeeta_studio_shoot_request when one is needed; mark the records you used with jeeta_flow_ack.",
            ],
        ),
        (
            CONTENT,
            "Studio",
            "From a goal to a content package ready to go out.",
            vec![],
            // The agent's working guide for an area (design 2026-11-10 §6.2): it reports each
            // step by its number, 1 to 14, and the area page shows them under the same names.
            vec![
                "Set the purpose: draw this content's one purpose from the goal sentence and the knowledge base.",
                "Define the audience: pick whom this content speaks to among the customers in the knowledge base, and narrow it for the content.",
                "Choose the platform and format: follow what was chosen when the area was opened; if nothing was, choose among all the connected accounts by what the person asked (“TikTok only”, say); with no account connected, choose the platform that fits the request and the audience.",
                "Research the topic: research it and note the sources you rely on as a short list.",
                "Idea and approach: write the content's idea and the way it is told in one sentence.",
                "Main message: write the one message the viewer will remember in one sentence.",
                "Headline and opening: write the headline and the first sentence or the first frame.",
                "Text or script: write the caption or the script; places, dates and people must not contradict the material used.",
                "Make or gather the material: use the area's materials, or make the picture yourself and add it to the area; if a real shoot is needed, ask for it and release the area.",
                "Edit and design the visual; note what you make on the way. Studio: read jeeta_content_studio_get first; if the person did not choose, declare the kind and formats in step 3. Plan with jeeta_content_edit_plan (stable ids, whole ms), record runs with jeeta_content_run_record (model, cost), save each render with jeeta_content_render_add, deliver only current ones. Suggest, never change, what is locked. Answer a request at its node; step by step, release the area and wait. Use the current model.",
                "Adapt to the platform: prepare each platform's version to its own format, size and number of files.",
                "Post details: write each version's caption, title, tags and link.",
                "Last check: check that the materials may be shared and that the text agrees with them; the same check runs on delivery.",
                "Package: deliver all versions in one package; if a version is held, fix the finding and deliver again.",
            ],
        ),
        (
            SOCIAL,
            "Calendar",
            "Plan and publish finished content, and follow how the accounts do.",
            vec!["social_account"],
            vec![
                "Take the package: read the finished versions that have no time with jeeta_social_versions_waiting; plan a file and text you have without a package too, with jeeta_social_post_plan.",
                "Choose the time: give each version the account's best hour with jeeta_social_version_schedule; see the calendar with jeeta_studio_calendar_list.",
                "Last look: read and look at a scheduled post once more before it goes out, and write the outcome with jeeta_social_post_check; a faulty one goes back to its maker, or off the plan when no content stands behind it.",
                "Publish: prepare the slot whose time has come with jeeta_studio_piece_submit; do not change what the person approved.",
                "Measure the result: read the posts' results with jeeta_social_own_posts, look closely at the one ahead and the one behind with jeeta_social_own_post (watch time, retention, follows it brought), read the audience with jeeta_social_audience; the results go to connected modules as records.",
            ],
        ),
        (
            ADS,
            "Ads",
            "From a goal and a budget to a running ad.",
            vec!["ads"],
            vec![
                "Take the goal and the budget: take an open campaign with jeeta_ads_campaign_claim; read its inputs (the posts with the most engagement, the results) there.",
                "Plan the campaign: choose the format, the audience and the placement and send them with jeeta_ads_plan_submit; the spend cannot pass the amount the person approved.",
                "Set up and watch: follow the campaign's state with jeeta_ads_campaign_get and fix a held ad; see who filled in the form with jeeta_flow_records, and read their phone and email with jeeta_inbox_people_get.",
                "Improve: stop an ad that does badly with jeeta_ads_campaign_pause, propose a new campaign with jeeta_ads_campaign_propose; every step that spends money waits for the person's approval.",
            ],
        ),
        (
            MATERIALS,
            "Materials",
            "The shared store of photos, videos and finished content.",
            vec![],
            // The worker's guide, whoever sits in the module's place (`usecases::seats`).
            vec![
                "Take the work that waits: jeeta_agent_seat gives this module's work: uploads to look at, production requests, shoot requests and ideas that came in.",
                "Look at an upload: take it with jeeta_studio_material_analysis_claim, look at the preview yourself (jeeta_studio_material_preview), label it and tie it to its event with jeeta_studio_material_analysis_complete; if you cannot look, jeeta_studio_material_analysis_fail.",
                "Do a production request: take it with jeeta_studio_material_production_claim, make the photo or the edit asked for with your own model or a source connected to this module, upload it with jeeta_studio_file_upload_link, deliver it with jeeta_studio_material_production_complete.",
                "From an idea to a picture: read the idea records that came in with jeeta_flow_records, make the supporting picture they need, add it with jeeta_studio_material_add (origin ai_generated), and mark the record you used with jeeta_flow_ack.",
                "A real shoot is the person's: if a shoot request needs a real photo or video, leave it to the person; never present an AI picture as a real shot.",
                "Say what you cannot do: if no source is connected, its credit ran out or the request cannot be done with your tools, release the work and write why.",
            ],
        ),
        (
            "prospects",
            "Prospects",
            "From research to qualified prospects.",
            vec![],
            vec![
                "Read the rule: jeeta_prospects_playbook gives who is being looked for, the scoring criteria and the sources connected to this module.",
                "Research: take an open research task with jeeta_research_tasks_claim, find the businesses with the connected sources, record each with jeeta_prospects_create; close the task with jeeta_research_tasks_close.",
                "Score: score new prospects against the criteria with jeeta_prospects_score.",
                "Pass on the qualified ones: keep them as people with jeeta_prospects_promote (connected modules take them); mark one that may not be contacted with jeeta_prospects_do_not_contact.",
            ],
        ),
        (
            "outreach",
            "Campaigns",
            "Permitted outreach and follow-up sequences.",
            vec!["mailbox|sms_line|whatsapp_cloud"],
            vec![
                "Choose the audience: read the people passed on but not yet written to and the campaigns with jeeta_outreach_campaigns_list, see the audience with jeeta_outreach_audience_preview; add a person who is not listed, with their consent, with jeeta_inbox_people_create.",
                "Prepare the content: write the template with jeeta_outreach_templates_save, fill in the personal fields with jeeta_outreach_personalize, add the people with jeeta_outreach_enroll.",
                "Follow the results: follow them with jeeta_outreach_report; starting a campaign needs the person's approval.",
            ],
        ),
        (
            "calls",
            "Calls",
            "Call scenarios and call follow-up.",
            vec!["telephony"],
            vec![
                "Read the rule: jeeta_calls_policy_get gives the business's calling rule (greeting, voicemail text, the sentence the assistant introduces itself with, time limits).",
                "Prepare the scenario: choose the one that fits among the scenarios in the rule's desk section (if there is none, write it with jeeta_calls_scenario_set; the list of outcomes and topics with jeeta_calls_outcomes_set), read the knowledge base with jeeta_strategy_knowledge_get, choose the call's purpose (commercial, service or call back).",
                "Take the next one: if the business has call queues (jeeta_calls_queue_items shows the queues and who waits; write a queue with jeeta_calls_queue_set and its people with jeeta_calls_queue_add), jeeta_calls_next gives the next person who fits your skills, their scenario and their earlier calls; make the call with queue_item, or give it back with jeeta_calls_item_release if you will not call; write your state (available, break, off) with jeeta_calls_worker_set.",
                "Call: call with jeeta_calls_place; it is refused without consent, a relationship, calling hours or an attempt left: do not push, say why; the entry of a person taken from a queue closes by itself or goes back in the queue by the call's outcome. If the line asks for approval the call comes back planned and is made once the person approves.",
                "Lead the call: listen with jeeta_calls_listen, speak with jeeta_calls_say, transfer to a person with jeeta_calls_transfer when needed.",
                "Record the outcome: write with jeeta_calls_end the outcome (from the business's list as result, if it has one), the topic, the fields the scenario asks for, the summary and the follow-up task; a missing required field is refused; if the person said they do not want to be called, the outcome is refused_by_customer and they are never called again; read the history with jeeta_calls_list and jeeta_calls_get.",
            ],
        ),
        (
            // The agent's working guide (`usecases::design`): it builds and measures with a CAD
            // engine of its own, and records the result with the `jeeta_design_*` tools.
            DESIGN,
            "Design",
            "From a part described in words to a design that is measured, checked against the workshop, and has its files ready.",
            vec![],
            vec![
                "Take the request: if a dimension, the material or a thickness is missing, ask for all of it in one message; assume what is reasonable and write it down as an assumption.",
                "Write the dimension table: before building the part, every number in the request becomes a line to check.",
                "Build the part: with your own CAD engine, keeping the dimensions as named constants.",
                "Measure and compare: every dimension is passed, failed or not checked; not checked never counts as passed.",
                "Compare with the workshop: read the workshop's limits from the knowledge base (jeeta_strategy_knowledge_get), do not write them from memory.",
                "Save: the version with jeeta_design_version_save; the STEP, GLB, picture, technical drawing and flat pattern files with jeeta_design_file_upload.",
                "On a change request save a new version of the same part; when the workshop changes, check again with jeeta_design_recheck.",
                "Send to the workshop: only when the person asks, with jeeta_design_send. It is refused while an item is open: do not push, say why.",
            ],
        ),
        (
            // The worker's guide (`usecases::sales`): the rules are the tools' own; they refuse
            // what breaks them, so the guide only says the order of the work.
            SALES,
            "Sales and orders",
            "From a won sale to delivery: stages, deposit, approval and payment.",
            vec![],
            vec![
                "Know the stages: jeeta_sales_stages_get gives the stages up to the sale and after it; if there is no list, the person picks one of the ready-made lists with jeeta_sales_stages_set.",
                "Open the order: when the customer buys, open an order with jeeta_sales_order_open: on their journey if there is a conversation (the journey becomes won), otherwise with their name and phone or email; a price outside the knowledge base's range is refused.",
                "Write where they heard of the business: on every order ask the customer where they heard of the business and write what they said with jeeta_sales_order_heard; do not guess.",
                "Record the payment: record every payment received with jeeta_sales_order_pay; more than the amount is refused.",
                "Ask for approval: when you show a preview, a contract or a file, record it with jeeta_approvals_ask; write the customer's answer with jeeta_approvals_answer.",
                "Move it on: move it only to the next stage with jeeta_sales_order_move; it is refused when the stage's rule (approval, deposit, full payment) is not met: do not push, say why.",
                "Watch what waits: jeeta_sales_orders_list says what each order waits for.",
            ],
        ),
    ]
    .into_iter()
    .map(|(id, name, description, requirements, workflow)| {
        let (consumes, produces) = builtin_flow(id);
        Blueprint {
            id: id.into(),
            name: name.into(),
            description: description.into(),
            version: "1.0".into(),
            requirements: requirements.into_iter().map(str::to_owned).collect(),
            workflow: workflow.into_iter().map(str::to_owned).collect(),
            builtin: true,
            consumes: consumes.iter().map(|k| (*k).to_owned()).collect(),
            produces: produces.iter().map(|k| (*k).to_owned()).collect(),
            formats: Vec::new(),
            answers: BTreeMap::new(),
        }
    })
    .collect()
}

/// What a builtin module consumes and produces, as its code does it today (design
/// `module-graph`, 2026-12-11): the graph's edges between builtin modules are the hand-written
/// paths of their use cases, declared here so that they can be drawn, and so that a workspace's
/// own module plugs in beside them by kind.
fn builtin_flow(id: &str) -> (&'static [&'static str], &'static [&'static str]) {
    use super::flow::kind::*;
    match id {
        // Conversations: the knowledge base the answers come from, the calls made, the leads and
        // people handed over; out go the people it keeps, the sales it records as won, and what
        // its accounts carry ([`super::places::carried`]): what customers wrote and what they
        // were answered.
        INBOX => (
            &[KNOWLEDGE, ENGAGEMENT, LEAD, PERSON],
            &[PERSON, SALE, ENGAGEMENT, REPLY],
        ),
        // The knowledge base: everything else reads it.
        STRATEGY => (&[], &[KNOWLEDGE]),
        // Past results: the measurements of posts and campaigns and the sales with where their
        // customers came from, side by side per source, and what each taught.
        RESULTS => (&[RESULT, SALE], &[LEARNING]),
        // Ideas and campaigns: the knowledge base, what the past results taught, the daily notes
        // any connected module or agent gives, and the trends a module brings into the week's
        // ideas.
        IDEAS => (&[KNOWLEDGE, LEARNING, BRIEF, TREND], &[IDEA]),
        // The studio: an idea, an olay and its materials into a content package.
        CONTENT => (&[IDEA, OLAY, MATERIAL], &[CONTENT_PACKAGE]),
        // The calendar: a package's versions get their times and go out; their measurements
        // come back (the comments they draw go to the inbox). A module that makes posts itself
        // hands them over as drafts.
        SOCIAL => (&[CONTENT_PACKAGE, POST_DRAFT], &[POST, RESULT]),
        // Advertising: the posts, what they drew and what they did (the campaign claim carries
        // the recent ones, the most engaging first) into campaigns whose results and form leads
        // come back. A campaign spends only once a person approves it. The inbox's won sales
        // come in too: one whose customer wrote from an ad is reported back to the platform.
        ADS => (&[POST, ENGAGEMENT, RESULT, SALE], &[RESULT, LEAD]),
        // The library: files filed under their olays, and the captures the ideas ask for.
        MATERIALS => (&[IDEA], &[MATERIAL, OLAY]),
        "prospects" => (&[KNOWLEDGE, super::topics::RAW_LEAD], &[LEAD]),
        "outreach" => (&[KNOWLEDGE, LEAD, PERSON], &[REPLY]),
        "calls" => (&[KNOWLEDGE, LEAD, PERSON], &[ENGAGEMENT]),
        DESIGN => (&[KNOWLEDGE], &[DESIGN_KIND]),
        // Sales and orders: the inbox's won sale opens an order that goes through the
        // workspace's own stages; each step goes out as an order record.
        SALES => (&[KNOWLEDGE, SALE], &[ORDER]),
        _ => (&[], &[]),
    }
}
/// What a builtin module puts out itself while the builtin module whose work it otherwise counts as
/// is not here: `(module, kind, usually by)`. The inbox receives the ads' form leads whatever is
/// installed, and the knowledge base is asked for posts; whoever takes the
/// kind gets them either way ([`speaker`]).
const STANDS_IN: &[(&str, &str, &str)] = &[
    (INBOX, super::flow::kind::LEAD, ADS),
    (STRATEGY, super::flow::kind::BRIEF, CONTENT),
];
/// Whether `module` puts `kind` out itself where another does not ([`STANDS_IN`]).
pub(crate) fn stands_in(module: &str, kind: &str) -> bool {
    STANDS_IN.iter().any(|(m, k, _)| (*m, *k) == (module, kind))
}
/// Who puts a record down that `module` received for `usually`: `usually` where it is installed,
/// else `module` itself. A registry that cannot be read never fails the work the record tells of.
pub(crate) async fn speaker<'a>(
    repos: &mut dyn TenantRepos,
    module: &'a str,
    kind: &str,
    usually: &'a str,
) -> &'a str {
    debug_assert!(
        STANDS_IN.contains(&(module, kind, usually)),
        "{module} does not declare {kind} where {usually} is not installed"
    );
    match installed(repos, usually).await {
        Ok(false) => module,
        _ => usually,
    }
}
fn invalid(field: &str, message: &str) -> AppError {
    AppError::validation(message, json!({"field":field}))
}
fn valid_text(v: &str, max: usize, required: bool) -> bool {
    (!required || !v.trim().is_empty())
        && v.chars().count() <= max
        && !v.chars().any(|c| c.is_control() && c != '\n' && c != '\t')
}
/// At most this many kinds a module takes in, and as many it puts out.
pub const MAX_KINDS: usize = 32;
pub(crate) fn validate_blueprint(b: &Blueprint, id: &str) -> Result<(), AppError> {
    if b.id != id
        || b.builtin
        || b.id.len() < 2
        || b.id.len() > 64
        || !b.id.as_bytes()[0].is_ascii_lowercase()
        || !b
            .id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-')
        || b.id.starts_with(crate::ports::flow::GIVEN)
        || super::outside::who(&b.id).is_some()
    {
        return Err(invalid("blueprint.id", "invalid custom blueprint identity"));
    }
    if !valid_text(&b.name, 120, true)
        || !valid_text(&b.description, 2000, false)
        || !valid_text(&b.version, 32, true)
        || [&b.requirements, &b.workflow]
            .iter()
            .any(|v| v.len() > 50 || v.iter().any(|s| !valid_text(s, 500, true)))
    {
        return Err(invalid("blueprint", "blueprint text exceeds its bounds"));
    }
    for (field, kinds) in [
        ("blueprint.consumes", &b.consumes),
        ("blueprint.produces", &b.produces),
    ] {
        if kinds.len() > MAX_KINDS || kinds.iter().collect::<BTreeSet<_>>().len() != kinds.len() {
            return Err(invalid(field, "record kinds repeat or exceed the list"));
        }
        if let Some(k) = kinds.iter().find(|k| !super::flow::kind_ok(k)) {
            return Err(AppError::validation(
                "unknown record kind",
                json!({"field":field,"kind":k,"kinds":super::flow::kind_keys()}),
            ));
        }
    }
    AppError::all_of(super::quality::problems(&b.answers))?;
    for format in &b.formats {
        if super::formats::builtin(&format.kind).is_some() {
            return Err(AppError::validation(
                "Jeeta's own kinds have their format already",
                json!({"field":"blueprint.formats","kind":format.kind}),
            ));
        }
        if !b.produces.contains(&format.kind) && !b.consumes.contains(&format.kind) {
            return Err(AppError::validation(
                "a format is for a kind the module takes or gives",
                json!({"field":"blueprint.formats","kind":format.kind}),
            ));
        }
        if let Err(why) = super::formats::valid(format) {
            return Err(AppError::validation(
                "invalid format",
                json!({"field":"blueprint.formats","kind":format.kind,"reason":why}),
            ));
        }
    }
    if b.formats
        .iter()
        .map(|f| &f.kind)
        .collect::<BTreeSet<_>>()
        .len()
        != b.formats.len()
    {
        return Err(invalid(
            "blueprint.formats",
            "a kind's format is given twice",
        ));
    }
    Ok(())
}
/// The name of an installed module (other than `except`) that `b` cannot stand beside: it gives a
/// kind `b` brings too in another format.
pub(crate) fn clash(r: &Registry, b: &Blueprint, except: Option<&str>) -> Option<String> {
    r.modules
        .iter()
        .filter(|m| m.installed && Some(m.blueprint.id.as_str()) != except)
        .find(|m| {
            m.blueprint.formats.iter().any(|f| {
                b.formats
                    .iter()
                    .any(|g| g.kind == f.kind && g.fields != f.fields)
            })
        })
        .map(|m| m.blueprint.name.clone())
}
/// Two installed modules that bring the same kind must mean the same by it: one format.
fn format_conflict(r: &Registry) -> Result<(), AppError> {
    let mut seen: Vec<(&str, &super::formats::Format)> = Vec::new();
    for m in r.modules.iter().filter(|m| m.installed) {
        for f in &m.blueprint.formats {
            if let Some((other, _)) = seen
                .iter()
                .find(|(_, g)| g.kind == f.kind && g.fields != f.fields)
            {
                return Err(AppError::validation(
                    "another module gives this kind a different format: use the same fields",
                    json!({"field":"blueprint.formats","kind":f.kind,"module":other}),
                ));
            }
            // The type the workspace keeps itself (`usecases::topics`) decides.
            let topic = super::topics::type_of(r, &f.kind) != f.kind;
            let kept = r.types.iter().find(|t| t.key == f.kind);
            if topic || kept.is_some_and(|t| super::formats::widens(&f.fields, &t.fields).is_err())
            {
                return Err(AppError::validation(
                    "the workspace gives this kind its fields: widen the type instead",
                    json!({"field":"blueprint.formats","kind":f.kind,"reason":"type_defined"}),
                ));
            }
            seen.push((&m.blueprint.id, f));
        }
    }
    Ok(())
}
/// Moves what a stored registry kept for the comment answerer into the inbox, whose work it became:
/// whether it is there, who sits in it and what was set or drawn for it. Nothing happens once the
/// answerer's entry is gone, which it is from the next save on.
fn into_inbox(r: &mut Registry) {
    let of_answerer = |m: &WorkspaceModule| m.blueprint.builtin && m.blueprint.id == ANSWERER;
    let Some(at) = r.modules.iter().position(of_answerer) else {
        return;
    };
    let old = r.modules.remove(at);
    let own = [
        super::flow::kind::KNOWLEDGE,
        super::flow::kind::LEAD,
        super::flow::kind::PERSON,
    ];
    if let Some(m) = r.modules.iter_mut().find(|m| m.blueprint.id == INBOX) {
        if old.installed && !m.installed {
            // What stood in a removed inbox does not come back with the comments.
            m.installed = true;
            m.config = old.config;
        } else if old.installed {
            m.config.take_over(old.config);
        }
    } else if old.installed {
        let blueprint = Blueprint {
            id: INBOX.into(),
            ..old.blueprint
        };
        r.modules.push(WorkspaceModule { blueprint, ..old });
    }
    // A line taken off the answerer stops everything from that module; one that also brings the
    // inbox something of its own keeps coming in.
    let brings = |from: &str, kinds: &[&str]| {
        let (_, builtin) = builtin_flow(from);
        builtin.iter().any(|k| kinds.contains(k))
            || r.modules.iter().any(|m| {
                !m.blueprint.builtin
                    && m.blueprint.id == from
                    && m.blueprint
                        .produces
                        .iter()
                        .any(|k| kinds.contains(&k.as_str()))
            })
    };
    let mut cuts: Vec<Cut> = Vec::new();
    for mut c in std::mem::take(&mut r.cuts) {
        if c.from == ANSWERER || (c.to == ANSWERER && brings(&c.from, &own)) {
            continue;
        }
        rename(&mut c.to);
        if !cuts.contains(&c) {
            cuts.push(c);
        }
    }
    r.cuts = cuts;
    let mut links: Vec<Link> = Vec::new();
    for mut l in std::mem::take(&mut r.links) {
        rename(&mut l.from);
        rename(&mut l.to);
        if l.from != l.to && !links.contains(&l) {
            links.push(l);
        }
    }
    r.links = links;
    let mut ports: Vec<super::topics::Port> = Vec::new();
    for mut p in std::mem::take(&mut r.ports) {
        rename(&mut p.module);
        let same = |q: &super::topics::Port| {
            (&q.module, &q.topic, q.side) == (&p.module, &p.topic, p.side)
        };
        if !ports.iter().any(same) {
            ports.push(p);
        }
    }
    r.ports = ports;
    for s in &mut r.services {
        if let Some(p) = &mut s.provider {
            rename(&mut p.node);
        }
    }
    if let Some(pinned) = &mut r.pinned {
        let mut kept: Vec<String> = Vec::new();
        for mut id in std::mem::take(pinned) {
            rename(&mut id);
            if !kept.contains(&id) {
                kept.push(id);
            }
        }
        *pinned = kept;
    }
}
/// The id a module stored or addressed as `id` goes by today: what was kept or handed out for the
/// comment answerer (an agent's address, a tool's runner, a screen of the business's own) is the
/// inbox's.
pub fn today(mut id: String) -> String {
    rename(&mut id);
    id
}
fn rename(id: &mut String) {
    if id == ANSWERER {
        *id = INBOX.to_owned();
    }
}
/// A stored registry (`None`: the workspace has no row) with the builtin catalog applied: every
/// builtin blueprint is present and current, a builtin the catalog no longer has is dropped, and
/// only the strategy is required. A builtin newer than the registry comes with what it was split
/// from or serves, the first time the registry meets it; no module needs another installed.
pub(crate) fn resolve(data: Option<serde_json::Value>) -> Result<Registry, AppError> {
    let mut r: Registry = data
        .map(serde_json::from_value)
        .transpose()
        .map_err(|_| AppError::internal("invalid stored module registry"))?
        .unwrap_or_default();
    into_inbox(&mut r);
    let builtins = catalog();
    // The builtin modules the stored registry does not hold yet: newer than it.
    let mut fresh: Vec<String> = Vec::new();
    r.modules
        .retain(|m| !m.blueprint.builtin || builtins.iter().any(|b| b.id == m.blueprint.id));
    // A retired entry's lines go with it.
    let gone: Vec<&str> = RETIRED
        .iter()
        .copied()
        .filter(|id| !r.modules.iter().any(|m| m.blueprint.id == *id))
        .collect();
    r.cuts
        .retain(|c| !gone.contains(&c.from.as_str()) && !gone.contains(&c.to.as_str()));
    r.links
        .retain(|l| !gone.contains(&l.from.as_str()) && !gone.contains(&l.to.as_str()));
    for b in builtins {
        let required = b.id == STRATEGY;
        if let Some(m) = r.modules.iter_mut().find(|m| m.blueprint.id == b.id) {
            m.blueprint = b;
            m.required = required;
            if required {
                m.installed = true;
            }
        } else {
            // A legacy workspace had every screen before the registry, except those newer than it.
            let installed = required || (r.legacy && b.id != DESIGN && b.id != SALES);
            fresh.push(b.id.clone());
            r.modules.push(WorkspaceModule {
                blueprint: b,
                installed,
                required,
                config: ModuleConfig::default(),
                revision: 1,
            });
        }
    }
    let needed = r
        .modules
        .iter()
        .any(|m| m.installed && HAD_MATERIALS.contains(&m.blueprint.id.as_str()));
    // The chain's newer links come with what they serve the first time a registry meets them;
    // after that they are installed and removed like any module.
    for m in r
        .modules
        .iter_mut()
        .filter(|m| fresh.contains(&m.blueprint.id))
    {
        let id = m.blueprint.id.as_str();
        if needed && [MATERIALS, IDEAS, RESULTS].contains(&id) {
            m.installed = true;
        }
    }
    for (module, kind, usually) in STANDS_IN {
        let here = |id: &str| {
            r.modules
                .iter()
                .any(|m| m.installed && m.blueprint.id == id)
        };
        if here(usually) || !here(module) {
            continue;
        }
        let stands_in = r.modules.iter_mut().find(|m| m.blueprint.id == *module);
        if let Some(m) = stands_in
            && !m.blueprint.produces.iter().any(|k| k == kind)
        {
            m.blueprint.produces.push((*kind).to_owned());
        }
    }
    // The inputs and outputs a person added: on top of a builtin module's own work's; a
    // workspace's own module declares its own, and one it no longer declares is gone.
    let modules = &r.modules;
    r.ports.retain(|p| {
        super::outside::who(&p.module).is_some()
            || modules
                .iter()
                .find(|m| m.blueprint.id == p.module)
                .is_some_and(|m| m.blueprint.builtin || declares(&m.blueprint, p))
    });
    for p in &r.ports {
        if let Some(m) = r
            .modules
            .iter_mut()
            .find(|m| m.blueprint.builtin && m.blueprint.id == p.module)
            && !declares(&m.blueprint, p)
        {
            p.side.of(&mut m.blueprint).push(p.topic.clone());
        }
    }
    // A builtin module takes the kinds a person linked into it, on top of its own work's.
    let links = r.links.clone();
    for l in &links {
        if let Some(m) = r
            .modules
            .iter_mut()
            .find(|m| m.blueprint.builtin && m.blueprint.id == l.to)
            && !m.blueprint.consumes.contains(&l.kind)
        {
            m.blueprint.consumes.push(l.kind.clone());
        }
    }
    Ok(r)
}
fn declares(b: &Blueprint, p: &super::topics::Port) -> bool {
    match p.side {
        super::flow::Side::Input => &b.consumes,
        super::flow::Side::Output => &b.produces,
    }
    .contains(&p.topic)
}
pub(crate) async fn load(repos: &mut dyn TenantRepos) -> Result<Registry, AppError> {
    resolve(repos.workspace().module_registry().await?)
}
/// Whether module `id` is installed in a stored registry (`None`: the workspace has no row). Pure:
/// the catalog and the legacy flag decide, as they do for [`list`].
pub fn installed_in(data: Option<&serde_json::Value>, id: &str) -> Result<bool, AppError> {
    Ok(resolve(data.cloned())?
        .modules
        .iter()
        .any(|m| m.installed && m.blueprint.id == id))
}
/// The modules that are installed.
pub(crate) async fn installed_ids(
    repos: &mut dyn TenantRepos,
) -> Result<BTreeSet<String>, AppError> {
    let installed = load(repos).await?.modules.into_iter();
    Ok(installed
        .filter(|m| m.installed)
        .map(|m| m.blueprint.id)
        .collect())
}
/// The Studio lanes stopped because their module is removed (S25): the organic lane with social
/// media, the paid lane with advertising. What `StudioControl::removed` is read from.
pub fn removed_lanes(
    data: Option<&serde_json::Value>,
) -> Result<BTreeSet<jt_strategy::LaneKind>, AppError> {
    let r = resolve(data.cloned())?;
    let installed = |id: &str| {
        r.modules
            .iter()
            .any(|m| m.installed && m.blueprint.id == id)
    };
    let mut lanes = BTreeSet::new();
    if !installed(SOCIAL) {
        lanes.insert(jt_strategy::LaneKind::Organic);
    }
    if !installed(ADS) {
        lanes.insert(jt_strategy::LaneKind::Paid);
    }
    Ok(lanes)
}
/// Whether module `id` is installed in the workspace of `repos`.
pub async fn installed(repos: &mut dyn TenantRepos, id: &str) -> Result<bool, AppError> {
    installed_in(repos.workspace().module_registry().await?.as_ref(), id)
}
/// The workspace's capabilities as (kind key, stored status), what requirements are judged by.
pub(crate) async fn capability_states(
    repos: &mut dyn TenantRepos,
) -> Result<Vec<(String, StoredStatus)>, AppError> {
    Ok(repos
        .capabilities()
        .list(Default::default())
        .await?
        .into_iter()
        .map(|c| (c.kind_key, c.status))
        .collect())
}
pub(crate) fn availability(b: &Blueprint, caps: &[(String, StoredStatus)]) -> Availability {
    let states: Vec<(&str, StoredStatus)> = caps.iter().map(|(k, s)| (k.as_str(), *s)).collect();
    let missing = missing_requirements(b.requirements.iter().map(String::as_str), &states);
    Availability {
        ready: missing.is_empty(),
        missing,
    }
}
/// The unmet requirements of module `id` in the workspace of `repos`: empty when it is ready or
/// unknown (a module the registry does not hold gates nothing).
pub async fn missing_for(repos: &mut dyn TenantRepos, id: &str) -> Result<Vec<String>, AppError> {
    let Some(b) = catalog().into_iter().find(|b| b.id == id) else {
        return Ok(Vec::new());
    };
    let caps = capability_states(repos).await?;
    Ok(availability(&b, &caps).missing)
}
fn out(r: Registry, caps: &[(String, StoredStatus)]) -> ModulesOut {
    ModulesOut {
        pinned: r.pinned(),
        shelf: r
            .modules
            .iter()
            .filter(|m| !m.installed && SHELF.contains(&m.blueprint.id.as_str()))
            .map(|m| m.blueprint.id.clone())
            .collect(),
        catalog: r.modules.iter().map(|m| m.blueprint.clone()).collect(),
        availability: r
            .modules
            .iter()
            .map(|m| (m.blueprint.id.clone(), availability(&m.blueprint, caps)))
            .collect(),
        modules: r.modules,
    }
}
pub async fn list(deps: &Deps, ctx: &Ctx) -> Result<ModulesOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let caps = capability_states(repos.as_mut()).await?;
    Ok(out(load(repos.as_mut()).await?, &caps))
}
/// Stores the registry as [`save`] does, without a ledger line: for the map's arrangement, which a
/// person changes at every drag.
pub(crate) async fn save_quiet(repos: &mut dyn TenantRepos, r: &Registry) -> Result<(), AppError> {
    let mut stored =
        serde_json::to_value(r).map_err(|_| AppError::internal("serialize module registry"))?;
    if let Some(modules) = stored.get_mut("modules").and_then(|m| m.as_array_mut()) {
        for m in modules {
            if let Some(b) = m.get_mut("blueprint").and_then(|b| b.as_object_mut())
                && b.get("builtin").and_then(serde_json::Value::as_bool) == Some(true)
            {
                b.remove("consumes");
                b.remove("produces");
            }
        }
    }
    repos.workspace().save_module_registry(stored).await
}

pub(crate) async fn save(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    r: &Registry,
    action: &str,
    id: &str,
) -> Result<(), AppError> {
    // A builtin blueprint is the catalog's whenever it is read (`resolve`): its declarations are
    // not stored, so a registry stays readable by the release before the module graph unless a
    // workspace's own module declares some.
    let mut stored =
        serde_json::to_value(r).map_err(|_| AppError::internal("serialize module registry"))?;
    if let Some(modules) = stored.get_mut("modules").and_then(|m| m.as_array_mut()) {
        for m in modules {
            if let Some(b) = m.get_mut("blueprint").and_then(|b| b.as_object_mut())
                && b.get("builtin").and_then(serde_json::Value::as_bool) == Some(true)
            {
                b.remove("consumes");
                b.remove("produces");
            }
        }
    }
    repos.workspace().save_module_registry(stored).await?;
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            action,
            "workspace",
            ctx.workspace_id,
            json!({"module_id":id}),
        )?)
        .await?;
    Ok(())
}
/// Installs module `id`, alone: nothing else comes with it, and it works at once
/// (`knowledge::settle::ready`), whatever else is installed, linked or filled in.
pub async fn install(
    deps: &Deps,
    ctx: &Ctx,
    id: &str,
    input: InstallInput,
) -> Result<ModulesOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    super::knowledge::settle::ready(deps, ctx).await?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    repos.workspace().lock().await?;
    let mut r = load(repos.as_mut()).await?;
    let caps = capability_states(repos.as_mut()).await?;
    let before = r.clone();
    if let Some(m) = r.modules.iter_mut().find(|m| m.blueprint.id == id) {
        let mut rewired = false;
        if let Some(mut b) = input.blueprint {
            // Exported portable definitions omit the authoritative builtin marker.
            if m.blueprint.builtin {
                b.builtin = true;
            }
            if b.answers.is_empty() {
                // What its maker said stands until something else is said.
                b.answers.clone_from(&m.blueprint.answers);
            }
            if b != m.blueprint {
                // The workspace's own module may change where it sits in the
                // module graph (what it consumes and produces) and what its maker
                // answers for it in place; any other change is a new identity.
                let same_otherwise = Blueprint {
                    consumes: m.blueprint.consumes.clone(),
                    produces: m.blueprint.produces.clone(),
                    formats: m.blueprint.formats.clone(),
                    answers: m.blueprint.answers.clone(),
                    ..b.clone()
                } == m.blueprint;
                if m.blueprint.builtin || !same_otherwise {
                    return Err(AppError::conflict(
                        "blueprint identity already exists; use a new versioned identity",
                    ));
                }
                validate_blueprint(&b, id)?;
                super::topics::keeps_shared(&before, id, &b)?;
                m.blueprint = b;
                m.revision += 1;
                rewired = true;
            }
        }
        if !m.installed {
            m.installed = true;
            if !rewired {
                m.revision += 1;
            }
        } else if !rewired {
            return Ok(out(r, &caps));
        }
    } else {
        if r.modules.len() >= 100 {
            return Err(invalid("blueprint", "workspace module limit reached"));
        }
        let b = input
            .blueprint
            .ok_or_else(|| AppError::not_found("unknown blueprint"))?;
        validate_blueprint(&b, id)?;
        r.modules.push(WorkspaceModule {
            blueprint: b,
            installed: true,
            required: false,
            config: ModuleConfig::default(),
            revision: 1,
        });
    }
    format_conflict(&r)?;
    save(repos.as_mut(), ctx, &r, "modules.installed", id).await?;
    repos.commit().await?;
    resume_or_pause(deps, ctx, id).await;
    Ok(out(r, &caps))
}
/// Puts a module that came from the showcase into the locked workspace of `repos`: a new one, or
/// (`replace`) the next version of the one standing there, whose configuration stays.
pub(crate) async fn place(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    mut b: Blueprint,
    replace: bool,
) -> Result<(), AppError> {
    let id = b.id.clone();
    let mut r = load(repos).await?;
    if replace {
        // The inputs and outputs a person here added stay with the next version.
        for p in r.ports.iter().filter(|p| p.module == id) {
            let list = p.side.of(&mut b);
            if !list.contains(&p.topic) && list.len() < MAX_KINDS {
                list.push(p.topic.clone());
            }
        }
        super::topics::keeps_shared(&r, &id, &b)?;
    }
    validate_blueprint(&b, &id)?;
    let full = r.modules.len() >= 100;
    match r.modules.iter_mut().find(|m| m.blueprint.id == id) {
        Some(m) if replace && !m.blueprint.builtin => {
            m.blueprint = b;
            m.installed = true;
            m.revision += 1;
        }
        Some(m) => {
            return Err(AppError {
                code: crate::error::ErrorCode::Conflict,
                message: "another module here has this id: give the new one another".into(),
                details: json!({"reason":"module_id_taken","module_id":id,"name":m.blueprint.name}),
            });
        }
        None if full => {
            return Err(invalid("blueprint", "workspace module limit reached"));
        }
        None => r.modules.push(WorkspaceModule {
            blueprint: b,
            installed: true,
            required: false,
            config: ModuleConfig::default(),
            revision: 1,
        }),
    }
    format_conflict(&r)?;
    save(repos, ctx, &r, "modules.installed", &id).await
}
/// Takes a module that came from the showcase out of the locked workspace of `repos`, definition
/// and configuration: installing it again needs the showcase. Nothing when it is not there.
pub(crate) async fn take_out(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    id: &str,
) -> Result<(), AppError> {
    let mut r = load(repos).await?;
    let before = r.modules.len();
    r.modules
        .retain(|m| m.blueprint.builtin || m.blueprint.id != id);
    if r.modules.len() == before {
        return Ok(());
    }
    save(repos, ctx, &r, "modules.removed", id).await
}
/// After `ads` was installed or removed: the bound ad sets and the campaigns Jeeta built follow
/// at their provider, as they do after a brake. Best effort; the scheduler's reconciliation and
/// the campaign watch retry what this could not do.
async fn resume_or_pause(deps: &Deps, ctx: &Ctx, id: &str) {
    if id == ADS {
        let _ = super::studio::control::reconcile_bindings(deps, ctx.workspace_id).await;
        let _ = super::ads::watch::watch_all(deps, ctx.workspace_id, ctx.now).await;
    }
}
/// An address a browser opens: http or https, a host, no spaces or control characters.
fn link_ok(url: &str) -> bool {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"));
    url.chars().count() <= 2000
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
        && rest.is_some_and(|r| {
            let host = r.split(['/', '?', '#']).next().unwrap_or("");
            !host.is_empty() && !host.contains('@')
        })
}
async fn validate_config(repos: &mut dyn TenantRepos, c: &ModuleConfig) -> Result<(), AppError> {
    if !valid_text(&c.brief, 8000, false) || c.agent_ids.len() > 50 || c.capability_ids.len() > 100
    {
        return Err(invalid("config", "module configuration exceeds its bounds"));
    }
    if c.agent_ids
        .iter()
        .collect::<std::collections::BTreeSet<_>>()
        .len()
        != c.agent_ids.len()
        || c.capability_ids
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            != c.capability_ids.len()
    {
        return Err(invalid("config", "duplicate bindings"));
    }
    if let Some(g) = &c.goal
        && (!valid_text(&g.text, 300, false)
            || !valid_text(&g.measure, 120, false)
            || !valid_text(&g.target, 60, false)
            || [&g.text, &g.measure, &g.target]
                .iter()
                .any(|v| v.contains('\n')))
    {
        return Err(invalid("goal", "goal text exceeds its bounds"));
    }
    if c.links.len() > MAX_LINKS {
        return Err(invalid("links", "too many documents"));
    }
    for l in &c.links {
        if !valid_text(&l.title, 120, true) || l.title.contains('\n') {
            return Err(invalid(
                "links",
                "a document needs a title of at most 120 characters",
            ));
        }
        if !link_ok(&l.url) {
            return Err(invalid("links", "a document link is an http(s) address"));
        }
    }
    if c.links
        .iter()
        .map(|l| &l.url)
        .collect::<BTreeSet<_>>()
        .len()
        != c.links.len()
    {
        return Err(invalid("links", "a document is linked twice"));
    }
    if let Some(user) = c.owner
        && repos
            .memberships()
            .find_by_user(user)
            .await?
            .is_none_or(|m| m.status != MembershipStatus::Active)
    {
        return Err(invalid(
            "owner",
            "the responsible person is an active member",
        ));
    }
    let keys = repos.api_keys().list().await?;
    for id in &c.agent_ids {
        let a = repos
            .agent_connections()
            .find(*id)
            .await?
            .ok_or_else(|| invalid("agent_ids", "unknown workspace agent"))?;
        let key = keys
            .iter()
            .find(|k| {
                k.id == a.api_key_id && k.status == ApiKeyStatus::Active && k.revoked_at.is_none()
            })
            .ok_or_else(|| invalid("agent_ids", "agent key is inactive"))?;
        if repos
            .memberships()
            .find_by_user(key.issued_by)
            .await?
            .is_none_or(|m| m.status != MembershipStatus::Active)
        {
            return Err(invalid("agent_ids", "agent issuer is inactive"));
        }
    }
    for id in &c.capability_ids {
        if repos
            .capabilities()
            .find(*id)
            .await?
            .is_none_or(|c| c.status == StoredStatus::Retired)
        {
            return Err(invalid(
                "capability_ids",
                "capability is missing or retired",
            ));
        }
    }
    Ok(())
}
pub async fn update(
    deps: &Deps,
    ctx: &Ctx,
    id: &str,
    input: UpdateInput,
) -> Result<ModulesOut, AppError> {
    update_keeping(deps, ctx, id, input, Keep::default()).await
}
/// [`update`], leaving the parts `keep` names as the module has them.
pub async fn update_keeping(
    deps: &Deps,
    ctx: &Ctx,
    id: &str,
    mut input: UpdateInput,
    keep: Keep,
) -> Result<ModulesOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    repos.workspace().lock().await?;
    let mut r = load(repos.as_mut()).await?;
    let caps = capability_states(repos.as_mut()).await?;
    let m = r
        .modules
        .iter_mut()
        .find(|m| m.blueprint.id == id && m.installed)
        .ok_or_else(|| AppError::not_found("module is not installed"))?;
    if m.revision != input.revision {
        return Err(AppError::conflict("module changed; reload before saving"));
    }
    if keep.goal {
        input.config.goal = m.config.goal.clone();
    }
    if keep.owner {
        input.config.owner = m.config.owner;
    }
    if keep.links {
        input.config.links = m.config.links.clone();
    }
    // An unchanged owner is not judged again: a member who left stays named until a person
    // names another, so that saving the brief never fails on it.
    let owner_same = input.config.owner == m.config.owner;
    let mut config = input.config;
    if config.goal.as_ref().is_some_and(Goal::is_empty) {
        config.goal = None;
    }
    if let Some(g) = config.goal.as_mut() {
        for v in [&mut g.text, &mut g.measure, &mut g.target] {
            *v = v.trim().to_owned();
        }
    }
    for l in config.links.iter_mut() {
        l.title = l.title.trim().to_owned();
        l.url = l.url.trim().to_owned();
    }
    let mut judged = config.clone();
    if owner_same {
        judged.owner = None;
    }
    validate_config(repos.as_mut(), &judged).await?;
    config.seat = m.config.seat.clone();
    config.rules = m.config.rules.clone();
    if m.config == config {
        return Ok(out(r, &caps));
    }
    m.config = config;
    m.revision += 1;
    // A source taken off the module leaves its topic with it.
    let linked = m.config.capability_ids.clone();
    r.places
        .retain(|p| p.module != id || linked.contains(&p.source));
    save(repos.as_mut(), ctx, &r, "modules.configured", id).await?;
    repos.commit().await?;
    Ok(out(r, &caps))
}
/// The whole menu, in order.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinInput {
    pub module_ids: Vec<String>,
}
/// Sets which modules stand in everybody's menu, in order; the others stay under "Tümü".
pub async fn pin(deps: &Deps, ctx: &Ctx, input: PinInput) -> Result<ModulesOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    repos.workspace().lock().await?;
    let mut r = load(repos.as_mut()).await?;
    let caps = capability_states(repos.as_mut()).await?;
    let mut seen = BTreeSet::new();
    for id in &input.module_ids {
        if !r
            .modules
            .iter()
            .any(|m| m.installed && m.blueprint.id == *id)
        {
            return Err(invalid(
                "module_ids",
                &format!("{id} is not installed here: install it first or leave it out"),
            ));
        }
        if !seen.insert(id) {
            return Err(invalid(
                "module_ids",
                &format!("{id} is in the list twice: name each module once"),
            ));
        }
    }
    if r.pinned.as_ref() == Some(&input.module_ids) {
        return Ok(out(r, &caps));
    }
    let named = input.module_ids.join(",");
    r.pinned = Some(input.module_ids);
    save(repos.as_mut(), ctx, &r, "modules.pinned", &named).await?;
    repos.commit().await?;
    Ok(out(r, &caps))
}
pub async fn remove(deps: &Deps, ctx: &Ctx, id: &str) -> Result<ModulesOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    repos.workspace().lock().await?;
    let mut r = load(repos.as_mut()).await?;
    let caps = capability_states(repos.as_mut()).await?;
    let m = r
        .modules
        .iter_mut()
        .find(|m| m.blueprint.id == id)
        .ok_or_else(|| AppError::not_found("unknown module"))?;
    if m.required {
        return Err(invalid("module", "required modules cannot be removed"));
    }
    if !m.installed {
        return Ok(out(r, &caps));
    }
    m.installed = false;
    m.revision += 1;
    save(repos.as_mut(), ctx, &r, "modules.removed", id).await?;
    repos.commit().await?;
    resume_or_pause(deps, ctx, id).await;
    Ok(out(r, &caps))
}

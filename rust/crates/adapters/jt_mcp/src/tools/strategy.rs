//! `jeeta_strategy_get`, `jeeta_strategy_knowledge_get`, `jeeta_strategy_list_versions` and
//! `jeeta_strategy_consultation` (reading the old versions' logs); and the agents' side of the
//! knowledge base: `jeeta_strategy_frame_apply`, `note_claim`, `note_file`, `note_release` and
//! `proposal_create`.
//!
//! The knowledge base (design 2026-11-19 §4) is read with `knowledge_get`; `get` answers it in
//! the shape older routines read the strategy (§5.4). The old consultation's writing tools
//! (start, record, sections, hypotheses, submit, approve, archive) are retired: the owner keeps
//! the knowledge base on its page, and agents change it through notes and proposals.
//!
//! Reading needs `workspace.read`; the agents' tools need a work permission (`frame_apply` the
//! one of each part it derives, which the use case checks).

use jt_app::ctx::Ctx;
use jt_app::usecases::Deps;
use jt_app::usecases::knowledge::{self, derive, notes, proposals};
use jt_app::usecases::strategy::{self, DEFAULT_CONSULTATION_PAGE};
use jt_strategy::{ConsultationEntryId, StrategyVersionId};
use jt_tenancy::Permission;
use schemars::{JsonSchema, Schema, json_schema};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{NoArgs, ToolDef, args, listed, to_json};
use crate::registry::{ToolFuture, schema_for};

pub(super) fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            use_case: "strategy.get",
            description: "Read the knowledge base in the shape older routines read the \
                          strategy: approved.sections.identity (product, voice and positioning \
                          from the owner's cards), prohibitions and goals (the owner's rules \
                          and goals), audience and prospecting (derived), hypotheses (the \
                          topics), and knowledge (everything jeeta_strategy_knowledge_get \
                          answers; null until the knowledge base is set up, which reading \
                          jeeta_strategy_knowledge_get does). approved is null until the \
                          knowledge base has a card. The owner's edits apply at once: nothing \
                          here waits for an approval. Prefer jeeta_strategy_knowledge_get. \
                          [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<NoArgs>,
            run: get,
        },
        ToolDef {
            use_case: "strategy.knowledge_get",
            description: "Read the knowledge base the owner keeps for agents: every card (key, \
                          title, body, attachments with short-lived links), the rules no agent \
                          may cross (prohibitions, the ad budget, the paid-message limit, which \
                          accounts' posts wait for the owner's approval), the goals, the notes \
                          the owner wrote (open ones bind at once, before they are filed), the \
                          pending proposals, and the frame (its number, the knowledge revision \
                          each part was derived from, which derivations are due, its audience, \
                          objective, topics with has_posts, closing topics and prospecting). \
                          Topic ids are what tools that ask for a hypothesis_id take. The \
                          owner's edits apply at once: read this at the start of every run. \
                          Before writing any piece, follow the voice card (key voice) and the \
                          visual style card (key visual_style) once the owner added one; a \
                          pending proposal is not a source (docs/operations/brand-scan.md). \
                          [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<NoArgs>,
            run: knowledge_get,
        },
        ToolDef {
            use_case: "strategy.frame_apply",
            description: "Apply what you derived from the knowledge base to the frame the \
                          engine works from. Send kb_revision as you read it \
                          (jeeta_strategy_knowledge_get revision) and parts, the derivations you \
                          answer: posting (audience, objective, topics; needs content.work) and \
                          prospecting (prospecting: icp, rubric, segments; needs \
                          prospects.work). Send only what changed: a topic that stays is sent with \
                          the same id, title, segment_key, angle and metric as knowledge_get \
                          frame.topics has it (leave out has_posts, and send cadence only for \
                          its organic lane); a segment or ICP entry that stays keeps its key and \
                          words; a part listed with nothing else is acknowledged as \
                          unchanged (applied false) and clears its knowledge_derive item. \
                          Topics: send every topic that should stay, with its id; one left out \
                          gets no new post, is listed under closing while it has planned posts \
                          (posts a person approved stay as they are), and is retired by the \
                          system after them. A segment a row still uses is kept for you \
                          (kept_segments). Identity, channels, prohibitions, goals and budgets \
                          are not yours: the system takes them from the cards and the owner's \
                          rules. paid_cadence (needs ads.work) sets the paid cadence of named \
                          topics and retires nothing; it may be sent alone, with parts empty. \
                          Refusals: CONFLICT kb_revision_ahead or derivation_stale (read \
                          jeeta_strategy_knowledge_get again and derive again), CONFLICT \
                          knowledge_empty (nothing to derive yet), VALIDATION with details.gaps \
                          naming your input's paths, part_not_listed, part_permission. A replay \
                          of request_key answers the first answer. [risk: WRITE]",
            permissions: &[
                Permission::ContentWork,
                Permission::ProspectsWork,
                Permission::AdsWork,
            ],
            schema: frame_apply_schema,
            run: frame_apply,
        },
        ToolDef {
            use_case: "strategy.note_claim",
            description: "Claim a note the owner wrote to the agents (a knowledge_note item of \
                          jeeta_work_pending) at expected_revision; the answer carries a \
                          claim_token, until when it lasts (30 minutes) and the note (text, \
                          links, file ids; jeeta_strategy_knowledge_get gives the files' \
                          short-lived links). Another agent's live claim is CONFLICT \
                          note_claimed with its until. Close it with jeeta_strategy_note_file, \
                          or give it back with jeeta_strategy_note_release. [risk: WRITE]",
            permissions: knowledge::WORK_PERMISSIONS,
            schema: note_claim_schema,
            run: note_claim,
        },
        ToolDef {
            use_case: "strategy.note_file",
            description: "Close the note you claimed with what it asks, as the owner's own \
                          words, in one call: cards (at most three: an existing card's whole \
                          new body at its expected_revision, keeping everything the owner \
                          wrote, or {new: {title, body}} when no card fits), attachments (the \
                          note's own files or links onto a card you file, by its index in \
                          cards), rules (a prohibition the owner states), goals (a goal the \
                          owner states), post_request ({}: the owner asks for a post; it opens \
                          a content as if the owner wrote the note in Studio: the \
                          note's text its brief, the note's images and MP4 videos its files, \
                          PDFs staying knowledge; the note records the content; with no content \
                          module it goes out as a brief to whichever module or agent takes \
                          briefs, with the note's id and files, and the note records no \
                          content), proposals (ids \
                          of proposals you made with \
                          jeeta_strategy_proposal_create for this note, after it was written, \
                          for what you inferred and the owner did not say; each still waiting \
                          for the owner). summary is one line in English the owner reads under the \
                          note. Dismiss ({dismiss: {reason}}, a reason in English that \
                          says where the answer is) only a note with nothing to act on. The ad \
                          budget, the message limit and the approval switch are the owner's \
                          alone: a note asking to change them is dismissed with a reason that \
                          sends the owner to Kurallar. Refusals: CONFLICT filing_removes_text \
                          (keep what the owner wrote), card_changed (read the card again and \
                          file again), note_withdrawn, not_claimed (claim it again), \
                          proposal_closed (the owner decided it or it expired), \
                          module_not_installed (nobody here takes a post_request: dismiss \
                          the note saying so); VALIDATION note_too_long (a post_request takes \
                          at most 2000 characters: file it as a card or dismiss it); NOT_FOUND \
                          no_such_proposal (not yours, or made before the note). A filing \
                          that changes a card the frame is derived from makes a \
                          knowledge_derive item: call jeeta_work_pending again after it. \
                          [risk: WRITE]",
            permissions: knowledge::WORK_PERMISSIONS,
            schema: note_file_schema,
            run: note_file,
        },
        ToolDef {
            use_case: "strategy.note_release",
            description: "Give a note you claimed back unfiled, with its claim_token: it is \
                          open again for any agent. [risk: WRITE]",
            permissions: knowledge::WORK_PERMISSIONS,
            schema: note_release_schema,
            run: note_release,
        },
        ToolDef {
            use_case: "strategy.proposal_create",
            description: "Propose to the owner a change you learned while working and the \
                          owner did not say: kind card_new (title and body), card_edit (card_id \
                          and the card's whole new body, optionally a title), rule_add (one \
                          prohibition, at most 500 characters) or goal_add (one goal, at most \
                          300), with a one-line reason in English. Nothing changes until the \
                          owner adds it in Knowledge base; it closes by itself after 14 days. At \
                          most 20 pending, 10 a day from one connection (CONFLICT \
                          too_many_proposals, proposal_rate); the same proposal pending twice is \
                          CONFLICT proposal_exists. A card_new may name the well-known card it \
                          makes with card_key (visual_style); while the workspace has a card of \
                          that key it is CONFLICT card_exists with its card_id (propose a \
                          card_edit of it instead). A replay of request_key answers the same \
                          proposal. [risk: WRITE]",
            permissions: knowledge::WORK_PERMISSIONS,
            schema: proposal_create_schema,
            run: proposal_create,
        },
        ToolDef {
            use_case: "strategy.list_versions",
            description: "Retired soon: the strategy is the knowledge base now; read \
                          jeeta_strategy_knowledge_get and apply with jeeta_strategy_frame_apply. \
                          List every version of the workspace's strategy, newest first, with \
                          its number, status and dates. Returns {versions: [...]}. \
                          [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<NoArgs>,
            run: list_versions,
        },
        ToolDef {
            use_case: "strategy.consultation",
            description: "Retired soon: the strategy is the knowledge base now; read \
                          jeeta_strategy_knowledge_get and apply with jeeta_strategy_frame_apply. \
                          Read one page of a version's consultation log, newest first: the \
                          questions, answers, assumptions, notes, section drafts, submission, \
                          approval and archiving. Page back with before_at and before_id set to \
                          the at and id of the previous page's last entry. Returns \
                          {entries: [...]}. [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<ConsultationArgs>,
            run: consultation,
        },
    ]
}
/// Which log, and which page of it.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ConsultationArgs {
    /// The version, from jeeta_strategy_get or jeeta_strategy_list_versions.
    version_id: Uuid,
    /// At most this many entries: 1 to 500, default 50.
    #[schemars(range(min = 1, max = 500))]
    limit: Option<u32>,
    /// The at of the previous page's last entry; given together with before_id.
    #[serde(default)]
    #[schemars(schema_with = "super::optional_date_time_schema")]
    before_at: Option<String>,
    /// The id of the previous page's last entry; given together with before_at.
    before_id: Option<Uuid>,
}

fn get<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let NoArgs {} = args(raw)?;
        to_json(&strategy::get(deps, ctx).await?)
    })
}

fn knowledge_get<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let NoArgs {} = args(raw)?;
        to_json(&jt_app::usecases::knowledge::read::knowledge_get(deps, ctx).await?)
    })
}

fn list_versions<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let NoArgs {} = args(raw)?;
        listed("versions", &strategy::list_versions(deps, ctx).await?)
    })
}

fn consultation<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let ConsultationArgs {
            version_id,
            limit,
            before_at,
            before_id,
        } = args(raw)?;
        let before = strategy::consultation_cursor(
            before_at.as_deref(),
            before_id.map(ConsultationEntryId),
        )?;
        let limit = limit.unwrap_or(DEFAULT_CONSULTATION_PAGE);
        let entries =
            strategy::consultation(deps, ctx, StrategyVersionId(version_id), limit, before).await?;
        listed("entries", &entries)
    })
}

// ---------------------------------------------------------------------------------------------
// The agents' side of the knowledge base (design 2026-11-19 §5.1)
// ---------------------------------------------------------------------------------------------

/// A segment of the audience, as `knowledge_get` frame.audience has it.
fn segment_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["key", "name", "description"],
        "properties": {
            "key": { "type": "string", "description": "2 to 32 of a-z, 0-9, _" },
            "name": { "type": "string" },
            "description": { "type": "string" }
        }
    })
}

/// A cadence of one lane: posts a week and the content types' shares.
fn cadence_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["slots_per_week", "content_types"],
        "properties": {
            "slots_per_week": { "type": "integer", "minimum": 0 },
            "exploration_bps": { "type": "integer", "minimum": 0, "maximum": 10000 },
            "content_types": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["key", "min_bps", "max_bps"],
                    "properties": {
                        "key": { "type": "string" },
                        "min_bps": { "type": "integer", "minimum": 0, "maximum": 10000 },
                        "max_bps": { "type": "integer", "minimum": 0, "maximum": 10000 }
                    }
                }
            }
        }
    })
}

/// `jeeta_strategy_frame_apply`'s arguments. The shapes of ICP entries and the rubric are those
/// of `knowledge_get` frame.prospecting (and of `jeeta_prospects_playbook`'s workspace section).
fn frame_apply_schema() -> Schema {
    let schema = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["request_key", "kb_revision"],
        "properties": {
            "request_key": { "type": "string", "minLength": 1, "maxLength": 128 },
            "kb_revision": {
                "type": "integer", "minimum": 0,
                "description": "The revision of jeeta_strategy_knowledge_get you derived from."
            },
            "parts": {
                "type": "array",
                "items": { "type": "string", "enum": ["posting", "prospecting"] },
                "description": "The derivations this call answers; empty only with paid_cadence."
            },
            "audience": {
                "type": "array", "items": segment_schema(),
                "description": "posting: every segment, kept ones exactly as frame.audience has them."
            },
            "objective": { "type": "string", "maxLength": 2000, "description": "posting" },
            "topics": {
                "type": "array",
                "maxItems": 30,
                "description": "posting: every topic that should stay (with its id) and the new ones (no id).",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["title", "segment_key", "angle", "metric"],
                    "properties": {
                        "id": { "type": ["string", "null"], "format": "uuid" },
                        "title": { "type": "string" },
                        "segment_key": { "type": "string" },
                        "angle": { "type": "string" },
                        "metric": { "type": "string" },
                        "prior_confidence": { "type": ["number", "null"], "minimum": 0, "maximum": 1 },
                        "cadence": {
                            "type": ["object", "null"],
                            "additionalProperties": false,
                            "properties": { "organic": cadence_schema() },
                            "description": "Organic only; leave it out to keep the topic's own (or the default for a new one)."
                        }
                    }
                }
            },
            "prospecting": {
                "type": "object",
                "required": ["icp", "rubric"],
                "description": "prospecting: icp (entries {key, name, segment_key, sectors, areas, signals, exclusions, size_hint, language?, daily_cap, backlog_target}), rubric ({criteria: [{key, name, description, weight}] summing to 100, qualify_at}) and segments (new audience segments the entries name). name is what the owner reads for an entry or a criterion: two to four words in English; a new key needs one, a kept key without one keeps its own.",
                "properties": {
                    "icp": { "type": "array", "items": { "type": "object" } },
                    "rubric": { "type": "object" },
                    "segments": { "type": "array", "items": segment_schema() }
                }
            },
            "paid_cadence": {
                "type": "array",
                "description": "ads.work: the paid cadence of named live topics; retires nothing.",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["topic_id", "cadence"],
                    "properties": {
                        "topic_id": { "type": "string", "format": "uuid" },
                        "cadence": cadence_schema()
                    }
                }
            }
        }
    });
    Schema::try_from(schema).expect("valid frame_apply schema")
}

fn note_claim_schema() -> Schema {
    json_schema!({
        "type": "object",
        "additionalProperties": false,
        "required": ["note_id", "expected_revision"],
        "properties": {
            "note_id": { "type": "string", "format": "uuid" },
            "expected_revision": { "type": "integer", "minimum": 1 }
        }
    })
}

fn note_release_schema() -> Schema {
    json_schema!({
        "type": "object",
        "additionalProperties": false,
        "required": ["note_id", "claim_token"],
        "properties": {
            "note_id": { "type": "string", "format": "uuid" },
            "claim_token": { "type": "string" }
        }
    })
}

fn note_file_schema() -> Schema {
    json_schema!({
        "type": "object",
        "additionalProperties": false,
        "required": ["note_id", "claim_token"],
        "properties": {
            "note_id": { "type": "string", "format": "uuid" },
            "claim_token": { "type": "string" },
            "request_key": {
                "type": "string", "minLength": 1, "maxLength": 128,
                "description": "Required to file; a dismissal needs none."
            },
            "summary": {
                "type": "string", "minLength": 1, "maxLength": 300,
                "description": "One line in English the owner reads under the note."
            },
            "cards": {
                "type": "array",
                "maxItems": 3,
                "items": {
                    "oneOf": [
                        {
                            "type": "object",
                            "additionalProperties": false,
                            "required": ["card_id", "expected_revision", "body"],
                            "properties": {
                                "card_id": { "type": "string", "format": "uuid" },
                                "expected_revision": { "type": "integer", "minimum": 1 },
                                "title": { "type": "string", "maxLength": 80 },
                                "body": {
                                    "type": "string", "maxLength": 8000,
                                    "description": "The card's whole new body, keeping what the owner wrote."
                                }
                            }
                        },
                        {
                            "type": "object",
                            "additionalProperties": false,
                            "required": ["new"],
                            "properties": {
                                "new": {
                                    "type": "object",
                                    "additionalProperties": false,
                                    "required": ["title", "body"],
                                    "properties": {
                                        "title": { "type": "string", "minLength": 1, "maxLength": 80 },
                                        "body": { "type": "string", "maxLength": 8000 }
                                    }
                                }
                            }
                        }
                    ]
                }
            },
            "attachments": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["card"],
                    "properties": {
                        "card": { "type": "integer", "minimum": 0, "description": "Index in cards." },
                        "file_id": { "type": "string", "format": "uuid" },
                        "url": { "type": "string" }
                    }
                }
            },
            "rules": { "type": "array", "maxItems": 10, "items": { "type": "string", "maxLength": 500 } },
            "goals": { "type": "array", "maxItems": 5, "items": { "type": "string", "maxLength": 300 } },
            "post_request": {
                "type": "object",
                "additionalProperties": false,
                "description": "{} when the owner asks for a post: a content opens as if the owner wrote the note in Studio (the note's text, its images and MP4 videos), or, with no content module, a brief goes out to whoever takes briefs."
            },
            "proposals": {
                "type": "array", "maxItems": 5,
                "items": { "type": "string", "format": "uuid" }
            },
            "dismiss": {
                "type": "object",
                "additionalProperties": false,
                "required": ["reason"],
                "properties": { "reason": { "type": "string", "minLength": 1 } }
            }
        }
    })
}

fn proposal_create_schema() -> Schema {
    json_schema!({
        "type": "object",
        "additionalProperties": false,
        "required": ["request_key", "kind", "body", "reason"],
        "properties": {
            "request_key": { "type": "string", "minLength": 1, "maxLength": 128 },
            "kind": { "type": "string", "enum": ["card_new", "card_edit", "rule_add", "goal_add"] },
            "card_id": { "type": "string", "format": "uuid", "description": "card_edit: the card." },
            "card_key": {
                "type": "string", "enum": ["visual_style"],
                "description": "card_new only: the well-known card it makes (visual_style: the brand scan's photo style and formats). The title defaults to the well-known one."
            },
            "title": { "type": "string", "maxLength": 80, "description": "card_new: required, unless card_key names a well-known card." },
            "body": { "type": "string", "minLength": 1, "maxLength": 8000 },
            "reason": {
                "type": "string", "minLength": 1, "maxLength": 300,
                "description": "One line in English."
            }
        }
    })
}

fn frame_apply<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let input: derive::FrameApplyInput = args(raw)?;
        to_json(&derive::frame_apply(deps, ctx, input).await?)
    })
}

fn note_claim<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let input: notes::NoteClaimInput = args(raw)?;
        to_json(&notes::note_claim(deps, ctx, input).await?)
    })
}

fn note_file<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let input: notes::NoteFileInput = args(raw)?;
        to_json(&notes::note_file(deps, ctx, input).await?)
    })
}

fn note_release<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let input: notes::NoteReleaseInput = args(raw)?;
        to_json(&notes::note_release(deps, ctx, input).await?)
    })
}

fn proposal_create<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let input: proposals::ProposalCreateInput = args(raw)?;
        to_json(&proposals::proposal_create(deps, ctx, input).await?)
    })
}

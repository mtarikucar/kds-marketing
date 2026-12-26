//! `jeeta_ideas_*`: the ideas module's own records (`jt_app::usecases::ideas`). Every production
//! starts from an idea; an idea's trace reads what came of it (its production, its posts, their
//! results).

use jt_app::ctx::Ctx;
use jt_app::usecases::Deps;
use jt_app::usecases::ideas;
use jt_tenancy::Permission;
use schemars::{Schema, json_schema};
use serde_json::{Value, json};

use super::{ToolDef, args, to_json};
use crate::registry::ToolFuture;

const READ: &[Permission] = &[
    Permission::ContentWork,
    Permission::ContentManage,
    Permission::SocialWork,
];

pub(super) fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            use_case: "ideas.list",
            description: "List the ideas, newest first (limit 1 to 200, 50 when left out; status \
                          to keep only some: new, accepted, in_production, parked, rejected). \
                          Each idea carries its trace: stage (idea, production, posted, \
                          measured), the production opened from it, its posts (status, format, \
                          channel, publish_at, published_at, url) and their measured results. \
                          counts gives how many ideas each status holds. Read it before you \
                          propose, so you do not write the same idea again. [risk: READ]",
            permissions: READ,
            schema: list_schema,
            run: list,
        },
        ToolDef {
            use_case: "ideas.get",
            description: "Read one idea (idea_id) with its trace, as jeeta_ideas_list gives it. \
                          [risk: READ]",
            permissions: READ,
            schema: get_schema,
            run: get,
        },
        ToolDef {
            use_case: "ideas.propose",
            description: "Write an idea down before anything is made: title (1 to 160), angle \
                          (what it says and how, the hook, why it may work), hypothesis_id (the \
                          knowledge base topic it tests), audience, format (story, feed_post, \
                          carousel, reel, tiktok_video), channel (instagram, tiktok, ...), \
                          goal_metric (what would show it worked), hook (the opening words or \
                          seconds, apart from the angle; score it with jeeta_ideas_hook_score), \
                          hook_pattern (the kind of opening, in your own words), sources (ids of the records \
                          it came from: a trend, a learning, a customer's question), day (the \
                          day it goes out, YYYY-MM-DD in Istanbul), shoot (what the owner has to \
                          shoot or upload for it, up to 500, in the owner's language), \
                          purpose (introduce, interest or sell: what the post is for), theme \
                          (the theme of its month, the same words for every idea of that month), \
                          material_ids (what it is made from): see jeeta_ideas_plan. It starts \
                          as new. Refused with idea_repeats (naming idea_id) when the same idea \
                          (same topic, same title's words) was written in the last 30 days and \
                          not rejected; and, for its files, as jeeta_ideas_plan says. [risk: WRITE]",
            permissions: READ,
            schema: propose_schema,
            run: propose,
        },
        ToolDef {
            use_case: "ideas.plan",
            description: "Plan an idea (idea_id): day (the day it goes out, YYYY-MM-DD in \
                          Istanbul, today up to a year ahead; null takes it off the calendar), \
                          shoot (what the owner has to shoot or upload for it: subject, angle, \
                          how many, in the owner's language, up to 500; null: nothing), \
                          purpose (introduce, interest or sell) and theme (the theme of its \
                          month), material_ids (the materials it is made from, all of them, up to 20). \
                          A field left out stays as it is. The plan is what the owner sees in \
                          the calendar's month: write it weeks ahead, with varied formats and a \
                          steady rhythm. An idea with shoot and no material is in the owner's \
                          list of things to shoot; a file they upload for it becomes its \
                          material. Five days before its day the idea's production opens by \
                          itself once it has what it needs, and its versions are scheduled on \
                          that day. An idea already in production only moves its day. A day \
                          that passed with nothing made: give it a new day or park it. Refused \
                          with status_change_not_allowed for a parked or rejected idea; and, \
                          naming material_id, with material_is_a_post (a slide drawn for a \
                          post: name its photos), material_not_publishable, or \
                          material_used_near (another post shows the file within 21 days of \
                          the day; day says when). [risk: WRITE]",
            permissions: READ,
            schema: plan_schema,
            run: plan,
        },
        ToolDef {
            use_case: "ideas.decide",
            description: "Decide on an idea (idea_id): status accepted (a new or parked one), \
                          parked or rejected (not yet in production; reason required), or new \
                          (bring a parked one back). Refused with status_change_not_allowed \
                          otherwise. [risk: WRITE]",
            permissions: &[Permission::ContentWork, Permission::ContentManage],
            schema: decide_schema,
            run: decide,
        },
        ToolDef {
            use_case: "ideas.start",
            description: "Open the production of an idea (idea_id, new or accepted): its goal \
                          is the idea's title and angle, its format the idea's; capability_ids \
                          (the accounts it is for), material_ids (what it starts from) and \
                          start_at are optional. The idea moves to in_production and its trace \
                          follows the production from then on. In a workspace without the content \
                          module nothing is opened here: the idea moves to in_production and is \
                          made elsewhere, by whoever takes the module's idea record. Every production starts from an \
                          idea: one opened another way writes its own. [risk: WRITE]",
            permissions: &[Permission::ContentManage],
            schema: start_schema,
            run: start,
        },
        ToolDef {
            use_case: "ideas.hook_score",
            description: "Write an idea's hook and score it before anything is made (idea_id): \
                          hook (the opening words or seconds, up to 300; left out, the idea's \
                          hook stays), pattern (the kind of opening in your own words: question, \
                          bold claim, before/after, ...), total (0 to 100), criteria (your own \
                          split, each 0 to 100, up to 10), note (why). New words drop the score \
                          the old ones had. Read jeeta_ideas_hooks first, so the score leans on \
                          what worked here. When the workspace set a lowest score, \
                          jeeta_ideas_start and a production opened from the idea are refused \
                          with hook_score_missing or hook_score_below_minimum (min_score, score) \
                          until the hook is scored that high. [risk: WRITE]",
            permissions: READ,
            schema: hook_score_schema,
            run: hook_score,
        },
        ToolDef {
            use_case: "ideas.hooks",
            description: "The hook library: every idea's hook, newest first (limit 1 to 200, \
                          100 when left out; pattern to keep one kind), with its pattern, score, \
                          idea status, stage (idea, production, posted, measured) and measured \
                          (the latest numbers of its posts, summed). patterns gives per pattern \
                          how many hooks, how many scored, average_score, how many measured and \
                          average_measured, so you see which openings worked for this account. \
                          min_score is the workspace's lowest score before production, null when \
                          none is set. [risk: READ]",
            permissions: READ,
            schema: hooks_schema,
            run: hooks,
        },
        ToolDef {
            use_case: "ideas.hook_rule_set",
            description: "Set the lowest hook score (min_score 0 to 100) an idea needs before a \
                          production is opened from it, or null to take the rule off. No rule is \
                          set until someone sets one. Productions the system opens for its own \
                          triggers are not held. [risk: WRITE]",
            permissions: &[Permission::ContentManage],
            schema: hook_rule_schema,
            run: hook_rule_set,
        },
    ]
}

fn uuid(description: &str) -> Value {
    json!({ "type": "string", "format": "uuid", "description": description })
}

fn purpose() -> Value {
    json!({ "type": "string", "enum": ["introduce", "interest", "sell"] })
}

fn status() -> Value {
    json!({ "type": "string", "enum": ["new", "accepted", "in_production", "parked", "rejected"] })
}

fn list_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "status": { "type": "array", "items": status(), "maxItems": 5 },
            "limit": { "type": "integer", "minimum": 1, "maximum": 200 },
        },
        "additionalProperties": false,
    })
}

fn get_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": { "idea_id": uuid("The idea.") },
        "required": ["idea_id"],
        "additionalProperties": false,
    })
}

fn propose_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "title": { "type": "string", "minLength": 1, "maxLength": 160 },
            "angle": { "type": "string", "maxLength": 1000 },
            "hypothesis_id": uuid("The knowledge base topic it tests."),
            "audience": { "type": "string", "maxLength": 300 },
            "format": { "type": "string", "enum": ["story", "feed_post", "carousel", "reel", "tiktok_video"] },
            "channel": { "type": "string", "maxLength": 300 },
            "goal_metric": { "type": "string", "maxLength": 300 },
            "sources": { "type": "array", "items": uuid("A record it came from."), "maxItems": 20 },
            "hook": { "type": "string", "maxLength": 300 },
            "hook_pattern": { "type": "string", "maxLength": 60 },
            "day": { "type": "string", "format": "date" },
            "shoot": { "type": "string", "maxLength": 500 },
            "purpose": purpose(),
            "theme": { "type": "string", "maxLength": 300 },
            "material_ids": { "type": "array", "items": uuid("A material."), "maxItems": 20 },
        },
        "required": ["title"],
        "additionalProperties": false,
    })
}

fn plan_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "idea_id": uuid("The idea."),
            "day": { "type": ["string", "null"], "format": "date" },
            "shoot": { "type": ["string", "null"], "maxLength": 500 },
            "purpose": purpose(),
            "theme": { "type": "string", "maxLength": 300 },
            "material_ids": { "type": "array", "items": uuid("A material."), "maxItems": 20 },
        },
        "required": ["idea_id"],
        "additionalProperties": false,
    })
}

fn decide_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "idea_id": uuid("The idea."),
            "status": { "type": "string", "enum": ["new", "accepted", "parked", "rejected"] },
            "reason": { "type": "string", "maxLength": 300 },
        },
        "required": ["idea_id", "status"],
        "additionalProperties": false,
    })
}

fn start_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "idea_id": uuid("The idea."),
            "start_at": { "type": "string", "format": "date-time" },
            "capability_ids": { "type": "array", "items": uuid("An account."), "maxItems": 100 },
            "material_ids": { "type": "array", "items": uuid("A material."), "maxItems": 100 },
        },
        "required": ["idea_id"],
        "additionalProperties": false,
    })
}

fn hook_score_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "idea_id": uuid("The idea."),
            "hook": { "type": "string", "minLength": 1, "maxLength": 300 },
            "pattern": { "type": "string", "maxLength": 60 },
            "total": { "type": "integer", "minimum": 0, "maximum": 100 },
            "criteria": {
                "type": "object",
                "maxProperties": 10,
                "additionalProperties": { "type": "integer", "minimum": 0, "maximum": 100 },
            },
            "note": { "type": "string", "maxLength": 300 },
        },
        "required": ["idea_id"],
        "additionalProperties": false,
    })
}

fn hooks_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "pattern": { "type": "string", "maxLength": 60 },
            "limit": { "type": "integer", "minimum": 1, "maximum": 200 },
        },
        "additionalProperties": false,
    })
}

fn hook_rule_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "min_score": { "type": ["integer", "null"], "minimum": 0, "maximum": 100 },
        },
        "required": ["min_score"],
        "additionalProperties": false,
    })
}

fn hook_score<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ideas::hook_score(d, c, args(v)?).await?) })
}

fn hooks<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ideas::hooks(d, c, args(v)?).await?) })
}

fn hook_rule_set<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ideas::hook_rule_set(d, c, args(v)?).await?) })
}

fn list<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ideas::list(d, c, args(v)?).await?) })
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct GetArgs {
    idea_id: uuid::Uuid,
}

fn get<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: GetArgs = args(v)?;
        to_json(&ideas::get(d, c, a.idea_id).await?)
    })
}

fn propose<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ideas::propose(d, c, args(v)?).await?) })
}

fn plan<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ideas::plan(d, c, args(v)?).await?) })
}

fn decide<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ideas::decide(d, c, args(v)?).await?) })
}

fn start<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ideas::start(d, c, args(v)?).await?) })
}
